// Every window's entry calls `mount(<App />)`. It wires: fonts + base CSS,
// live settings (context), custom background, watchdog pong, "window ready" signal, and
// disables browser behaviors that make a desktop app feel like a web page.

import "@fontsource-variable/schibsted-grotesk";
import "@fontsource-variable/big-shoulders-display";
import "./base.css";

import { Component, createContext, StrictMode, useCallback, useContext, useEffect, useState, type ErrorInfo, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { app as appApi, settingsApi } from "./api";
import { on, onSelf } from "./rpc";
import { fontsLoaded, settleWithin } from "./settle";
import { applyTheme, type AppliedTheme } from "./theme";
import type { DeepPartial, Settings } from "./types";

type Update = (patch: DeepPartial<Settings>) => Promise<Settings>;

const SettingsContext = createContext<{ settings: Settings; update: Update } | null>(null);

/** Live settings for this window. Always non-null inside `mount`. */
export function useSettings(): [Settings, Update] {
  const ctx = useContext(SettingsContext);
  if (!ctx) throw new Error("useSettings outside mount()");
  return [ctx.settings, ctx.update];
}

export interface MountOptions {
  /** Transparent window (tray menu, toast, overlays). */
  transparent?: boolean;
  /** Paint the user's custom background (settings, onboarding, tray). */
  allowBackground?: boolean;
  /** Report ready automatically after first paint (default true). */
  autoReady?: boolean;
}

function SettingsRoot({ initial, children, opts }: { initial: Settings; children: ReactNode; opts: MountOptions }) {
  const [settings, setSettings] = useState(initial);

  useEffect(() => on<Settings>("settings:changed", setSettings), []);
  useEffect(() => {
    void applyTheme(settings, { allowBackground: opts.allowBackground });
  }, [settings.appearance.customBackground, settings.appearance.mode, settings.appearance.lowPower]); // eslint-disable-line react-hooks/exhaustive-deps

  const update = useCallback<Update>(async (patch) => {
    const next = await settingsApi.update(patch);
    setSettings(next);
    return next;
  }, []);

  return <SettingsContext.Provider value={{ settings, update }}>{children}</SettingsContext.Provider>;
}

/** Send a client-side error to the Rust log. Never throws. */
export function reportClientError(message: string): void {
  try {
    void appApi.clientLog("error", message.slice(0, 2000)).catch(() => {});
  } catch {
    /* reporting must never raise */
  }
}

const errText = (e: unknown): string => (e instanceof Error ? `${e.name}: ${e.message}
${e.stack ?? ""}` : String(e));

// A matte black panel: transparent windows (tray, overlays) must not show loose
// text over the desktop. base.css is loaded before mount, so the tokens exist.
const noticeStyle = {
  margin: 8,
  padding: 20,
  borderRadius: "var(--r-l)",
  background: "var(--panel)",
  border: "1px solid var(--panel-border)",
  boxShadow: "var(--panel-shadow)",
  color: "var(--text)",
  fontFamily: "var(--font)",
  fontSize: "var(--fs-m)",
  lineHeight: 1.5,
} as const;

function ErrorNotice({ detail }: { detail?: string }) {
  return (
    <div role="alert" style={noticeStyle}>
      <strong>Algo salió mal en esta ventana.</strong>
      <p style={{ margin: "8px 0 0" }}>Cerrala y volvé a abrirla. Si sigue pasando, mirá el registro en Configuración › Diagnóstico.</p>
      {detail && <p style={{ margin: "8px 0 0", opacity: 0.7 }}>{detail}</p>}
    </div>
  );
}

/** Top-level boundary: a render error shows a short message instead of a blank window. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  componentDidCatch(error: Error, info: ErrorInfo) {
    reportClientError(`render error: ${errText(error)}
${info.componentStack ?? ""}`);
  }
  render() {
    return this.state.failed ? <ErrorNotice /> : this.props.children;
  }
}

function reportGlobalErrors() {
  window.addEventListener("error", (e) => reportClientError(`window.onerror: ${e.message} (${e.filename}:${e.lineno})`));
  window.addEventListener("unhandledrejection", (e) => reportClientError(`unhandledrejection: ${errText(e.reason)}`));
}

function blockBrowserBehaviors() {
  const debug = import.meta.env.DEV;
  window.addEventListener("contextmenu", (e) => {
    const t = e.target as HTMLElement | null;
    // Keep the native menu (copy/paste) inside editable fields.
    if (t && (t.closest("input, textarea, [contenteditable='true']") || debug)) return;
    e.preventDefault();
  });
  // Stop webview defaults (reload, print, find, zoom, devtools in release).
  // preventDefault does not stop propagation: pages still receive the keys
  // and may implement their own Ctrl+P, Ctrl+F…
  window.addEventListener(
    "keydown",
    (e) => {
      const k = e.key.toLowerCase();
      const ctrl = e.ctrlKey || e.metaKey;
      const reload = k === "f5" || (ctrl && k === "r");
      const browserUi = ctrl && !e.altKey && ["p", "f", "g", "u", "j", "+", "-", "=", "0"].includes(k);
      const devtools = !debug && (k === "f12" || (ctrl && e.shiftKey && k === "i"));
      if (reload || browserUi || devtools) e.preventDefault();
    },
    { capture: true },
  );
  // No wheel listener here: a non-passive one makes every scroll wait on JS,
  // and WebView2 already ignores Ctrl+wheel and pinch zoom (zoom hotkeys are
  // off in every window, which disables both).
  // Dropping a file on a window must never navigate away.
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => e.preventDefault());
}

/** Mount a window's root component. */
export async function mount(node: ReactNode, opts: MountOptions = {}): Promise<void> {
  if (opts.transparent) document.body.classList.add("transparent");
  blockBrowserBehaviors();
  reportGlobalErrors();
  onSelf("watchdog:ping", () => void appApi.pong().catch(() => {}));

  const root = createRoot(document.getElementById("root")!);
  let initial: Settings;
  let theme: AppliedTheme;
  try {
    initial = await settingsApi.get();
    // A known background applies at once; its image decodes while React renders.
    theme = await applyTheme(initial, { allowBackground: opts.allowBackground });
  } catch (e) {
    // Still show the window, with the error, instead of leaving it hidden.
    reportClientError(`initial settings load failed: ${errText(e)}`);
    root.render(<ErrorNotice detail="No se pudo leer la configuración." />);
    requestAnimationFrame(() => requestAnimationFrame(() => void appApi.windowReady().catch(() => {})));
    return;
  }

  root.render(
    <StrictMode>
      <ErrorBoundary>
        <SettingsRoot initial={initial} opts={opts}>
          {node}
        </SettingsRoot>
      </ErrorBoundary>
    </StrictMode>,
  );
  if (opts.autoReady !== false) {
    // Two frames: React committed and the browser painted. Then the faces
    // that text asked for and the background image (both capped), so the
    // window never shows the fallback font, reflows or paints the image late.
    // Prewarmed windows only wait here while hidden.
    requestAnimationFrame(() =>
      requestAnimationFrame(async () => {
        await Promise.all([fontsLoaded(250), settleWithin(theme.decoded, 300)]);
        void appApi.windowReady().catch(() => {});
      }),
    );
  }
}
