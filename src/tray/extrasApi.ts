// Optional tray entries (Settings › Funciones opcionales). The menu calls
// these only while their setting is on.
import { call } from "../shared/rpc";

/** Rust emits it (bool) whenever the hotkeys are paused or resumed. */
export const EVENT_HOTKEYS_PAUSED = "hotkeys:paused";

export const trayExtras = {
  /** S9 "Captura con espera": a toast counts down, then the capture opens. */
  startDelayedCapture: () => call<boolean>("capture", "startDelayed"),
  /** S11: whether every hotkey is paused right now. */
  hotkeysPaused: () => call<boolean>("hotkeys", "paused"),
  /** S11 "Pausar atajos" / "Reanudar atajos", PrintScreen included. */
  setHotkeysPaused: (paused: boolean) => call<boolean>("hotkeys", "setPaused", { paused }),
};
