// Recordings that did not finish saving (app closed or crashed mid-video).
// Lives with the captures history: it is content to act on, not an option.

import { FolderOpen, RotateCcw, Scissors, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { app, recording } from "../shared/api";
import { orTell } from "../shared/tell";
import type { PendingVideo } from "../shared/types";
import { Button, ConfirmButton, Group, formatBytes, formatWhen } from "../shared/ui";
import { useFocusNeighbour } from "./focus";
import { Notice } from "./parts";
import { errorText } from "./useSectionSave";

export function PendingVideos() {
  const [items, setItems] = useState<PendingVideo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [recovered, setRecovered] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const load = useCallback(() => {
    recording
      .pendingList()
      .then((l) => (setItems(l), setError(null)))
      .catch((e) => setError(errorText(e, "No se pudo leer la lista de videos pendientes.")));
  }, []);
  useEffect(load, [load]);
  const focusNext = useFocusNeighbour(".pending-videos .list-row button:last-child", items?.length ?? 0);

  const recover = async (id: string) => {
    setBusy(id);
    try {
      const { path } = await recording.recover(id);
      setRecovered((r) => ({ ...r, [id]: path }));
      void app.toast("Video recuperado").catch(() => {});
    } catch (e) {
      setError(errorText(e, "No se pudo recuperar ese video."));
    } finally {
      setBusy(null);
    }
  };
  const discard = async (id: string) => {
    try {
      await recording.discard(id);
      load();
    } catch (e) {
      setError(errorText(e));
    }
  };

  if (!error && !items?.length) return null;
  return (
    <Group title="Videos pendientes de recuperación" aside={<span className="muted small">Grabaciones que no se terminaron de guardar</span>}>
      <div className="group-pad">
    <div className="list pending-videos">
      {error && <Notice tone="error">{error}</Notice>}
      {(items ?? []).map((v, i) => {
        const path = recovered[v.id];
        return (
          <div key={v.id} className="list-row">
            <div className="list-row__text">
              <strong>Grabación · {formatWhen(v.createdAt)}</strong>
              <span className="muted small">
                {v.segments} {v.segments === 1 ? "tramo" : "tramos"} · {formatBytes(v.sizeBytes)}
              </span>
            </div>
            {path ? (
              <>
                <Button size="s" icon={<FolderOpen size={14} />} onClick={() => orTell(app.revealPath(path), "No se pudo mostrar el archivo.")}>
                  Mostrar
                </Button>
                <Button size="s" icon={<Scissors size={14} />} onClick={() => void recording.openTrimmer(path).catch((e) => setError(errorText(e)))}>
                  Recortar
                </Button>
              </>
            ) : (
              <>
                <Button size="s" variant="primary" icon={<RotateCcw size={14} />} loading={busy === v.id} onClick={() => void recover(v.id)}>
                  Recuperar
                </Button>
                <ConfirmButton icon={<Trash2 size={14} />} label="Descartar" confirmLabel="¿Descartar?" onConfirm={() => (focusNext(i), void discard(v.id))} />
              </>
            )}
          </div>
        );
      })}
    </div>
      </div>
    </Group>
  );
}
