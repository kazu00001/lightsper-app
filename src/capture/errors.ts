// User-facing messages for failures in the capture page (C9).
const BY_CODE: Record<string, string> = {
  capture_closed: "La captura ya se cerró.",
  empty_selection: "Elegí un área antes de continuar.",
  area_too_small: "El área es muy chica. Arrastrá un recuadro más grande.",
  missing_file: "El archivo ya no existe.",
  decode: "No se pudo abrir la imagen.",
};
export const GENERIC = "No se pudo terminar la captura. Probá de nuevo.";

/** Spanish text for any thrown value: known codes map to their message,
 *  Rust errors keep their (already Spanish) message, anything else is generic. */
export function friendlyMessage(e: unknown): string {
  const code = e && typeof e === "object" && "code" in e ? String((e as { code: unknown }).code) : "";
  if (code && BY_CODE[code]) return BY_CODE[code];
  if (code && code !== "internal" && e instanceof Error && e.message) return e.message;
  return GENERIC;
}

/** Technical one-liner for the Rust log. */
export function describeError(e: unknown): string {
  if (e instanceof Error) {
    const d = (e as { detail?: string }).detail;
    return `${e.name}: ${e.message}${d ? ` (${d})` : ""}`;
  }
  return String(e);
}
