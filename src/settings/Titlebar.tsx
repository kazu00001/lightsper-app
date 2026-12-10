// Custom window titlebar: drag region + own minimize / maximize / close.
// Close hides the window (lib.rs HIDE_ON_CLOSE keeps settings prewarmed).

import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { Logo } from "../shared/ui";

export function Titlebar({ title, children }: { title?: string; children?: ReactNode }) {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const w = getCurrentWindow();
    let un: (() => void) | null = null;
    let dead = false;
    let timer = 0;
    const read = () => void w.isMaximized().then((m) => !dead && setMaximized(m)).catch(() => {});
    read();
    // A drag-resize fires `resized` every frame: ask once it settles instead
    // of one IPC round trip per frame.
    void w
      .onResized(() => {
        window.clearTimeout(timer);
        timer = window.setTimeout(read, 80);
      })
      .then((u) => (dead ? u() : (un = u)))
      .catch(() => {});
    return () => {
      dead = true;
      window.clearTimeout(timer);
      un?.();
    };
  }, []);

  const w = () => getCurrentWindow();
  return (
    <div className="titlebar" data-tauri-drag-region>
      <div className="titlebar__brand" data-tauri-drag-region>
        <Logo size={18} />
        <span data-tauri-drag-region>Lightsper</span>
        {title && (
          <span className="titlebar__section" data-tauri-drag-region>
            {title}
          </span>
        )}
      </div>
      <div className="titlebar__spacer" data-tauri-drag-region>
        {children}
      </div>
      <div className="titlebar__buttons">
        <button type="button" aria-label="Minimizar" title="Minimizar" onClick={() => void w().minimize()}>
          <Minus size={15} />
        </button>
        <button type="button" aria-label={maximized ? "Restaurar" : "Maximizar"} title={maximized ? "Restaurar" : "Maximizar"} onClick={() => void w().toggleMaximize()}>
          {maximized ? <Copy size={13} style={{ transform: "scaleX(-1)" }} /> : <Square size={12} />}
        </button>
        <button type="button" className="is-close" aria-label="Cerrar" title="Cerrar" onClick={() => void w().close()}>
          <X size={16} />
        </button>
      </div>
    </div>
  );
}
