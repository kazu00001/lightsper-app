// Settings navigation model: sections, groups (S4), search and the ids that
// `settings:navigate` / `app.openSettings(section)` may send.

export type GroupId = "prefs" | "space" | "app";

export type SectionId =
  | "transcription"
  | "appearance"
  | "hotkeys"
  | "capture"
  | "sounds"
  | "extras"
  | "dictionary"
  | "history"
  | "clipboard"
  | "transcribe-file"
  | "app"
  | "power"
  | "updates"
  | "diagnostics";

export interface SectionDef {
  id: SectionId;
  group: GroupId;
  title: string;
  subtitle: string;
  keywords: string[];
}

export const GROUPS: { id: GroupId; title: string }[] = [
  { id: "prefs", title: "Preferencias" },
  { id: "space", title: "Tu espacio" },
  { id: "app", title: "Aplicación" },
];

/** Groups shown on the sidebar rail: all of them, in order. */
export const LIST_GROUPS = GROUPS;

export const SECTIONS: SectionDef[] = [
  {
    id: "transcription",
    group: "prefs",
    title: "Transcripción",
    subtitle: "Tu voz, con tus preferencias",
    keywords: ["groq", "clave", "motor", "local", "whisper", "modelo", "idioma", "micrófono", "pegar", "copiar", "silencios", "tramos", "dictado", "dictar", "voz", "privacidad", "nube", "sin conexión", "offline", "traducir", "puntuación", "idioma del audio", "reducir los silencios", "micrófono siempre listo"],
  },
  {
    id: "appearance",
    group: "prefs",
    title: "Apariencia",
    subtitle: "Tus indicadores, a tu manera",
    keywords: ["tema", "temas", "fondo", "carpeta", "color", "tamaño", "papeles", "ola", "escalera", "ciruela", "indicador", "modo de color", "oscuro", "claro", "tamaño de la isla", "posición de los controles"],
  },
  {
    id: "hotkeys",
    group: "prefs",
    title: "Atajos",
    subtitle: "Un atajo propio para cada cosa",
    keywords: ["atajo", "teclado", "tecla", "combinación", "impr pant", "imprimir pantalla", "dictado", "mouse", "ratón", "raton", "botón", "botones", "ocupado", "en uso"],
  },
  {
    id: "capture",
    group: "prefs",
    title: "Capturas y video",
    subtitle: "Cómo se sacan, se graban y se guardan",
    keywords: ["captura", "video", "grabación", "grabación hacia atrás", "replay", "audio", "recuadro", "copiar al soltar", "fps", "cursor", "transcribir", "transcripción", "voz", "pantalla", "carpeta de guardado", "calidad", "micrófono", "sistema"],
  },
  {
    id: "sounds",
    group: "prefs",
    title: "Sonidos",
    subtitle: "Inicio y fin de grabación",
    keywords: ["sonido", "sonidos", "audio", "laboratorio", "volumen", "pares", "pitido", "silenciar"],
  },
  {
    id: "extras",
    group: "prefs",
    title: "Funciones opcionales",
    subtitle: "Extras que prendés si los querés",
    keywords: ["opcional", "opcionales", "extras", "números", "espera", "temporizador", "pegado rápido", "pausar atajos", "jugar", "cortar solo al dejar de hablar", "mantener apretado para hablar", "dictar y enviar", "pulido con ia", "editar con la voz", "captura con espera", "resaltar los clics"],
  },
  {
    id: "dictionary",
    group: "space",
    title: "Diccionario personal",
    subtitle: "Palabra detectada → corrección",
    keywords: ["reglas", "corrección", "palabras", "reemplazo", "nueva regla", "sugerencias", "corregir", "reemplazar"],
  },
  {
    id: "history",
    group: "space",
    title: "Historial",
    subtitle: "Transcripciones, capturas y videos",
    keywords: ["transcripciones", "capturas", "videos", "buscar", "recuperación", "pendientes"],
  },
  {
    id: "clipboard",
    group: "space",
    title: "Portapapeles",
    subtitle: "Lo que copiás, guardado en tu PC",
    keywords: ["incógnito", "borrado", "capacidad", "estante", "panel", "fijado", "historial del portapapeles", "privacidad", "contraseñas", "borrar", "copiar", "modo incógnito", "borrado automático", "vaciar el historial", "apps excluidas"],
  },
  {
    id: "transcribe-file",
    group: "space",
    title: "Transcribir un archivo",
    subtitle: "Arrastrá un audio o un video y obtené el texto",
    keywords: ["archivo", "audio", "video", "mp3", "wav", "mp4", "grabación", "reunión", "arrastrar", "subir", "importar"],
  },
  {
    id: "app",
    group: "app",
    title: "Aplicación",
    subtitle: "Arranque y guía de inicio",
    keywords: ["iniciar", "inicio", "arranque", "computadora", "pc", "guía", "bienvenida", "privacidad", "bandeja", "segundo plano", "windows", "exportar configuración", "importar configuración", "restablecer configuración"],
  },
  {
    id: "power",
    group: "app",
    title: "Consumo",
    subtitle: "Cuánta memoria usa la app",
    keywords: ["consumo", "memoria", "ram", "rendimiento", "ahorro", "ultra ahorro", "liviano", "completo", "bajo consumo", "batería", "bateria", "animaciones", "lento", "pesado"],
  },
  {
    id: "updates",
    group: "app",
    title: "Actualizaciones",
    subtitle: "Vos elegís cuándo instalar",
    keywords: ["versión", "actualizar", "novedades", "reiniciar", "descargar"],
  },
  {
    id: "diagnostics",
    group: "app",
    title: "Diagnóstico",
    subtitle: "Reinicio y registro de la sesión",
    keywords: ["registro", "logs", "eventos", "reiniciar", "carpetas", "vigilancia", "errores", "privacidad", "datos", "problemas"],
  },
];

const ALIASES: Record<string, SectionId> = {
  groq: "transcription",
  dictation: "transcription",
  voice: "transcription",
  theme: "appearance",
  folder: "appearance",
  shortcuts: "hotkeys",
  replay: "capture",
  video: "capture",
  recording: "capture",
  media: "history",
  about: "app",
  autostart: "app",
  update: "updates",
  logs: "diagnostics",
  optional: "extras",
  diagnostic: "diagnostics",
};

export function resolveSection(id: string | null | undefined): SectionId | null {
  if (!id) return null;
  const key = id.trim().toLowerCase().split(/[#/?]/)[0];
  if (SECTIONS.some((s) => s.id === key)) return key as SectionId;
  return ALIASES[key] ?? null;
}

/** Lowercase, accent-free text for matching. */
export function fold(s: string): string {
  return s
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .trim();
}

/** Spanish function words that join the words of a label ("Idioma del audio"). */
const FUNCTION_WORDS = new Set(["de", "del", "la", "las", "el", "los", "y", "con", "en", "al", "a", "un", "una", "para", "por"]);

/** Section ids matching the query, best first (title > subtitle > keyword). */
export function searchSections(query: string): SectionId[] {
  const q = fold(query);
  if (!q) return SECTIONS.map((s) => s.id);
  const words = q.split(/\s+/);
  // Function words need not match; a query made only of them still filters by them.
  const content = words.filter((w) => !FUNCTION_WORDS.has(w));
  const terms = content.length ? content : words;
  const scored: { id: SectionId; score: number; order: number }[] = [];
  SECTIONS.forEach((s, order) => {
    const title = fold(s.title);
    const sub = fold(s.subtitle);
    const kws = s.keywords.map(fold);
    let score = 0;
    for (const t of terms) {
      let best = 0;
      if (title.startsWith(t)) best = 6;
      else if (title.includes(t)) best = 5;
      else if (kws.some((k) => k.startsWith(t))) best = 3;
      else if (kws.some((k) => k.includes(t))) best = 2;
      else if (sub.includes(t)) best = 1;
      if (!best) return; // every term must match somewhere
      score += best;
    }
    scored.push({ id: s.id, score, order });
  });
  return scored.sort((a, b) => b.score - a.score || a.order - b.order).map((x) => x.id);
}
