// Export and import of the settings file (S12): native dialogs here, the
// validation and the apply on the Rust side (settings::rpc).

import { open, save } from "@tauri-apps/plugin-dialog";
import { settingsApi } from "../../shared/api";

const FILTERS = [{ name: "Configuración de Lightsper", extensions: ["json"] }];

export type BackupResult = "done" | "cancelled";

export function exportFileName(now: Date = new Date()): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `lightsper-configuracion-${now.getFullYear()}-${p(now.getMonth() + 1)}-${p(now.getDate())}.json`;
}

export async function exportSettings(now: Date = new Date()): Promise<BackupResult> {
  const path = await save({ title: "Exportar configuración", defaultPath: exportFileName(now), filters: FILTERS });
  if (typeof path !== "string") return "cancelled";
  await settingsApi.exportTo(path);
  return "done";
}

/** Rejects with the Rust side's Spanish message when the file is not a valid configuration. */
export async function importSettings(): Promise<BackupResult> {
  const path = await open({ title: "Importar configuración", multiple: false, directory: false, filters: FILTERS });
  if (typeof path !== "string") return "cancelled";
  await settingsApi.importFrom(path);
  return "done";
}
