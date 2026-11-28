// Every window's entry calls `mount(<App />)`. It wires: fonts + base CSS,
// live settings (context), custom background, watchdog pong, "window ready" signal, and
// disables browser behaviors that make a desktop app feel like a web page.

import "@fontsource-variable/schibsted-grotesk";
import "@fontsource-variable/big-shoulders-display";
import "./base.css";

import { createContext, StrictMode, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { app as appApi, settingsApi } from "./api";
import { on, onSelf } from "./rpc";
import { applyTheme } from "./theme";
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
  }, [settings.appearance.customBackground]); // eslint-disable-line react-hooks/exhaustive-deps

  const update = useCallback<Update>(async (patch) => {
    const next = await settingsApi.update(patch);
    setSettings(next);
    return next;
  }, []);

  return <SettingsContext.Provider value={{ settings, update }}>{children}</SettingsContext.Provider>;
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
  // No pinch/ctrl-wheel zoom.
  window.addEventListener("wheel", (e) => e.ctrlKey && e.preventDefault(), { passive: false });
  // Dropping a file on a window must never navigate away.
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => e.preventDefault());
}

/** Mount a window's root component. */
export async function mount(node: ReactNode, opts: MountOptions = {}): Promise<void> {
  if (opts.transparent) document.body.classList.add("transparent");
  blockBrowserBehaviors();
  onSelf("watchdog:ping", () => void appApi.pong().catch(() => {}));

  const initial = await settingsApi.get();
  await applyTheme(initial, { allowBackground: opts.allowBackground });

  const root = createRoot(document.getElementById("root")!);
  root.render(
    <StrictMode>
      <SettingsRoot initial={initial} opts={opts}>
        {node}
      </SettingsRoot>
    </StrictMode>,
  );
  if (opts.autoReady !== false) {
    // Two frames: React committed and the browser painted.
    requestAnimationFrame(() => requestAnimationFrame(() => void appApi.windowReady().catch(() => {})));
  }
}
