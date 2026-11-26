// Text for every hotkeys.validate/set check code (src-tauri/src/hotkeys.rs).
// Each message says what happened and what to do next. Spanish everywhere;
// English only for the bilingual onboarding.

type Lang = "es" | "en";

const TEXT: Record<Lang, Record<string, string>> = {
  es: {
    reserved_escape: "Escape queda reservado para salir. Elegí otra tecla.",
    needs_modifier: "Agregá Ctrl, Alt o Win para no bloquear la escritura.",
    invalid: "Esa combinación no es válida. Probá con otra.",
    busy_recording: "Terminá la grabación para cambiar los atajos.",
    missing_key: "Esa tecla no existe en tu teclado. Elegí otra.",
    in_use: "Otra app ya usa ese atajo. Elegí otra combinación.",
    duplicate: "Ese atajo ya lo usa otra función de CaptionTool. Elegí otra combinación.",
    fallback: "No se pudo guardar el atajo. Probá de nuevo.",
  },
  en: {
    reserved_escape: "Escape is reserved for closing. Pick another key.",
    needs_modifier: "Add Ctrl, Alt or Win so typing isn't blocked.",
    invalid: "That combination isn't valid. Try another one.",
    busy_recording: "Finish the recording to change shortcuts.",
    missing_key: "That key doesn't exist on your keyboard. Pick another one.",
    in_use: "Another app already uses that shortcut. Pick another combination.",
    duplicate: "Another CaptionTool shortcut already uses it. Pick another combination.",
    fallback: "Couldn't save the shortcut. Try again.",
  },
};

export const HOTKEY_ERROR_CODES = Object.keys(TEXT.es).filter((k) => k !== "fallback");

export function hotkeyErrorText(e: { code: string; message?: string | null } | null | undefined, lang: Lang = "es"): string {
  if (!e) return "";
  const t = TEXT[lang];
  const msg = (e.message ?? "").trim();
  if (e.code === "duplicate" && lang === "es" && msg) {
    // The core names the action that already owns the combination.
    return `${msg} Elegí otra combinación.`;
  }
  if (t[e.code] && e.code !== "fallback") return t[e.code];
  // Unknown code: the core message is Spanish, so only Spanish may reuse it.
  return lang === "es" && msg ? msg : t.fallback;
}
