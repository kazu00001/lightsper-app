import { FolderOpen, RefreshCw, RotateCw, ShieldCheck } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { app, type AppInfo } from "../../shared/api";
import { orTell } from "../../shared/tell";
import type { LogLine, Settings } from "../../shared/types";
import { Button, ConfirmButton, Field, Group, IconButton, Segmented, Toggle } from "../../shared/ui";
import { CopyButton, EmptyState, Notice, SectionHeader, copyToClipboard } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

type Level = "all" | "warn" | "error";

const DIRS: { key: "data" | "videos" | "pictures" | "sessions" | "logs"; label: string }[] = [
  { key: "data", label: "Datos de la app" },
  { key: "pictures", label: "Capturas" },
  { key: "videos", label: "Videos" },
  { key: "sessions", label: "Sesiones de audio" },
  { key: "logs", label: "Registros (para soporte)" },
];

const isWarn = (l: LogLine) => /warn/i.test(l.level);
const isError = (l: LogLine) => /error/i.test(l.level);

// One formatter for every row: building it per line is the costly part.
const TIME = new Intl.DateTimeFormat("es", { hour: "2-digit", minute: "2-digit", second: "2-digit" });

export function lineText(l: LogLine): string {
  return `${TIME.format(l.ts)} ${l.level.toUpperCase().padEnd(5)} ${l.target}: ${l.message}`;
}

const sameLine = (a: LogLine | undefined, b: LogLine | undefined) => a?.ts === b?.ts && a?.level === b?.level && a?.message === b?.message;

/** The polled log, or the previous array when nothing changed, so the box skips the re-render. */
export function nextLogs(prev: LogLine[] | null, next: LogLine[]): LogLine[] {
  return prev && prev.length === next.length && sameLine(prev[0], next[0]) && sameLine(prev.at(-1), next.at(-1)) ? prev : next;
}

/** The engine as the user knows it, for the header and the support text. */
export function engineLabel(t: Settings["transcription"]): string {
  return t.engine === "local" ? `Local (whisper.cpp, modelo ${t.localModel})` : `Groq (${t.groqModel})`;
}

const SUPPORT_LOG_LINES = 30;
// A Groq key anywhere in a log line is blanked: the text is meant to be pasted in a ticket.
const redact = (s: string) => s.replace(/gsk_[A-Za-z0-9_-]+/g, "gsk_***");

/** Plain-text block for support: versions, engine, a short settings summary and the last log lines. Never reads a secret. */
export function supportText(info: AppInfo | null, s: Settings, logs: LogLine[] | null): string {
  const lines = [
    info ? `Lightsper ${info.version}` : "Lightsper (versión no disponible)",
    `Fecha de compilación: ${info?.buildDate || "no disponible"}`,
    `Windows: ${info?.windowsBuild || "no disponible"}`,
    `Motor de transcripción: ${engineLabel(s.transcription)}`,
    "",
    "Ajustes relevantes",
    `Idioma: ${s.transcription.language}`,
    `Pegar automáticamente: ${s.transcription.autoPaste ? "sí" : "no"}`,
    `Tema: ${s.appearance.theme} (${s.appearance.mode})`,
    `Iniciar con la computadora: ${s.app.autostart ? "sí" : "no"}`,
    `Atajos: dictado ${s.hotkeys.dictation || "-"}, captura ${s.hotkeys.capture || "-"}, grabación ${s.hotkeys.record || "-"}, portapapeles ${s.hotkeys.clipboard || "-"}`,
    "",
    `Últimas líneas del registro${logs ? "" : " (no disponible)"}`,
    ...(logs ?? []).slice(-SUPPORT_LOG_LINES).map((l) => redact(lineText(l))),
  ];
  return lines.join("\n");
}

export function DiagnosticsSection() {
  const sv = useSectionSave();
  const [logs, setLogs] = useState<LogLine[] | null>(null);
  const [level, setLevel] = useState<Level>("all");
  const [error, setError] = useState<string | null>(null);
  const [restartError, setRestartError] = useState<string | null>(null);
  const [dirs, setDirs] = useState<Record<string, string> | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  const load = useCallback(() => {
    app
      .logs()
      .then((l) => (setLogs((prev) => nextLogs(prev, l)), setError(null)))
      .catch((e) => setError(errorText(e, "No se pudo leer el registro.")));
  }, []);
  useEffect(() => {
    load();
    // Live while this section is open; cheap (in-memory ring buffer).
    const id = window.setInterval(() => document.visibilityState === "visible" && load(), 3000);
    return () => window.clearInterval(id);
  }, [load]);
  useEffect(() => {
    void app.dataDirs().then(setDirs).catch(() => {});
    void app.info().then(setInfo).catch(() => {});
  }, []);

  const shown = useMemo(() => {
    const l = logs ?? [];
    const f = level === "error" ? l.filter(isError) : level === "warn" ? l.filter((x) => isWarn(x) || isError(x)) : l;
    return f.slice(-500);
  }, [logs, level]);

  useLayoutEffect(() => {
    const el = boxRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [shown]);

  const counts = useMemo(() => ({ warn: (logs ?? []).filter(isWarn).length, error: (logs ?? []).filter(isError).length }), [logs]);

  return (
    <>
      <SectionHeader id="diagnostics" />

      <Group title="Esta instalación" aside={<CopyButton label="Copiar información para soporte" onCopy={() => copyToClipboard(supportText(info, sv.settings, logs))} />}>
        <Field label="Versión" hint={info ? `Compilada el ${info.buildDate}` : undefined}>
          <span style={{ fontVariantNumeric: "tabular-nums" }}>{info?.version ?? "…"}</span>
        </Field>
        <Field label="Windows">
          <span style={{ fontVariantNumeric: "tabular-nums" }}>{info?.windowsBuild || "…"}</span>
        </Field>
        <Field label="Motor de transcripción">
          <span style={{ fontVariantNumeric: "tabular-nums" }}>{engineLabel(sv.settings.transcription)}</span>
        </Field>
      </Group>

      <Group title="Vigilancia">
        <Field label="Reiniciar Lightsper" hint="Cierra y vuelve a abrir la app. No perdés la configuración ni el historial.">
          <ConfirmButton size="m" icon={<RotateCw size={16} />} label="Reiniciar" confirmLabel="¿Reiniciar ahora?" onConfirm={() => (setRestartError(null), void app.restart().catch((e) => setRestartError(errorText(e, "No se pudo reiniciar. Probá de nuevo."))))} />
        </Field>
        {restartError && <Notice tone="error">{restartError}</Notice>}
      </Group>

      <Group
        title="Registro de eventos de la sesión"
        aside={
          <div className="row-gap">
            <Segmented
              label="Nivel"
              value={level}
              onChange={setLevel}
              options={[
                { value: "all", label: "Todo" },
                { value: "warn", label: `Avisos${counts.warn ? ` (${counts.warn})` : ""}` },
                { value: "error", label: `Errores${counts.error ? ` (${counts.error})` : ""}` },
              ]}
            />
            <IconButton size="s" label="Actualizar" onClick={load}>
              <RefreshCw size={16} />
            </IconButton>
            <CopyButton label="Copiar registro" onCopy={() => copyToClipboard(shown.map(lineText).join("\n"))} />
          </div>
        }
      >
        {error && (
          <div className="group-pad">
            <Notice tone="error">{error}</Notice>
          </div>
        )}
        {logs && !shown.length ? (
          <EmptyState icon={<ShieldCheck size={22} />} title={level === "all" ? "Todavía no hay eventos" : "Sin avisos ni errores en esta sesión"} />
        ) : (
          <div
            ref={boxRef}
            className="logs"
            role="log"
            aria-label="Registro de eventos"
            onScroll={(e) => {
              const el = e.currentTarget;
              stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
            }}
          >
            {shown.map((l, i) => (
              <div key={i} className={`log log--${isError(l) ? "error" : isWarn(l) ? "warn" : "info"}`}>
                {lineText(l)}
              </div>
            ))}
          </div>
        )}
      </Group>

      <Group title="Carpetas">
        {DIRS.map((d) => (
          <Field key={d.key} label={d.label} hint={dirs?.[d.key] ?? "…"}>
            <Button size="s" icon={<FolderOpen size={14} />} disabled={!dirs?.[d.key]} onClick={() => dirs && orTell(app.openPath(dirs[d.key]), "No se pudo abrir la carpeta.")}>
              Abrir
            </Button>
          </Field>
        ))}
      </Group>

      {sv.settings.dev.prototypes && (
        <Group title="Modo oculto">
          <Field label="Modo de prototipos" hint="Muestra el simulador de grabación en Apariencia.">
            <Toggle label="Modo de prototipos" checked onChange={() => sv.save({ dev: { prototypes: false } })} />
          </Field>
        </Group>
      )}
    </>
  );
}
