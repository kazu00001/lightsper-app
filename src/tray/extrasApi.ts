// Optional tray entries (Settings › Funciones opcionales). The menu calls
// these only while their setting is on.
import { call } from "../shared/rpc";

export const trayExtras = {
  /** S9 "Captura con espera": a toast counts down, then the capture opens. */
  startDelayedCapture: () => call<boolean>("capture", "startDelayed"),
};
