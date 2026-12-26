import { describe, expect, it } from "vitest";
import { GROUPS, LIST_GROUPS, SECTIONS, resolveSection, searchSections } from "./sections";

describe("settings sections model", () => {
  it("groups sections exactly as the spec: Preferencias, Tu espacio, Aplicación", () => {
    expect(GROUPS.map((g) => g.title)).toEqual(["Preferencias", "Tu espacio", "Aplicación"]);
    const byGroup = (g: string) => SECTIONS.filter((s) => s.group === g).map((s) => s.id);
    expect(byGroup("prefs")).toEqual(["transcription", "appearance", "hotkeys", "capture", "sounds", "extras"]);
    expect(byGroup("space")).toEqual(["dictionary", "history", "clipboard", "transcribe-file"]);
    expect(byGroup("app")).toEqual(["app", "power", "updates", "diagnostics"]);
  });

  it("lists every group on the sidebar rail, Tu espacio included", () => {
    expect(LIST_GROUPS.map((g) => g.id)).toEqual(["prefs", "space", "app"]);
  });

  it("uses the spec subtitles", () => {
    const get = (id: string) => SECTIONS.find((s) => s.id === id)!;
    expect(get("transcription").subtitle).toBe("Tu voz, con tus preferencias");
    expect(get("appearance").subtitle).toBe("Tus indicadores, a tu manera");
  });

  it("an empty query lists every section", () => {
    expect(searchSections("")).toEqual(SECTIONS.map((s) => s.id));
    expect(searchSections("   ")).toEqual(SECTIONS.map((s) => s.id));
  });

  it("matches titles and keywords ignoring case and accents", () => {
    expect(searchSections("groq")[0]).toBe("transcription");
    expect(searchSections("TEMA")[0]).toBe("appearance");
    expect(searchSections("atajo")[0]).toBe("hotkeys");
    expect(searchSections("grabacion hacia atras")).toContain("capture");
    expect(searchSections("diccionário")).toEqual(["dictionary"]);
    expect(searchSections("incognito")).toContain("clipboard");
  });

  it("finds sections by common words users type", () => {
    expect(searchSections("dictado")).toContain("transcription");
    expect(searchSections("dictado")).toContain("hotkeys");
    expect(searchSections("mouse")).toContain("hotkeys");
    expect(searchSections("ratón")).toContain("hotkeys");
    expect(searchSections("privacidad")).toEqual(expect.arrayContaining(["transcription", "clipboard"]));
  });

  it("ranks a title hit above a keyword hit", () => {
    const r = searchSections("historial");
    expect(r[0]).toBe("history");
  });

  it("returns nothing for an unknown term", () => {
    expect(searchSections("zzzz")).toEqual([]);
  });

  it("ignores function words between the words of a query", () => {
    expect(searchSections("atajo de teclado")).toEqual(["hotkeys"]);
  });

  it("still filters by a function word typed on its own", () => {
    const r = searchSections("y");
    expect(r).toContain("capture");
    expect(r).not.toContain("transcription");
  });

  it.each([
    { query: "Idioma del audio", section: "transcription" },
    { query: "Reducir los silencios", section: "transcription" },
    { query: "Micrófono siempre listo", section: "transcription" },
    { query: "Modo de color", section: "appearance" },
    { query: "Modo oscuro", section: "appearance" },
    { query: "Claro", section: "appearance" },
    { query: "Tamaño de la isla", section: "appearance" },
    { query: "Posición de los controles", section: "appearance" },
    { query: "Cortar solo al dejar de hablar", section: "extras" },
    { query: "Mantener apretado para hablar", section: "extras" },
    { query: "Dictar y enviar", section: "extras" },
    { query: "Pulido con IA", section: "extras" },
    { query: "Editar con la voz", section: "extras" },
    { query: "Captura con espera", section: "extras" },
    { query: "Resaltar los clics", section: "extras" },
    { query: "Iniciar con la computadora", section: "app" },
    { query: "Iniciar con la PC", section: "app" },
    { query: "Exportar configuración", section: "app" },
    { query: "Importar configuración", section: "app" },
    { query: "Importar", section: "app" },
    { query: "Restablecer configuración", section: "app" },
    { query: "Modo incógnito", section: "clipboard" },
    { query: "Borrado automático", section: "clipboard" },
    { query: "Vaciar", section: "clipboard" },
    { query: "Vaciar el historial", section: "clipboard" },
    { query: "Apps excluidas", section: "clipboard" },
    { query: "Nueva regla", section: "dictionary" },
    { query: "Sugerencias", section: "dictionary" },
    { query: "Corregir", section: "dictionary" },
    { query: "Reemplazar", section: "dictionary" },
  ])("typing $query finds $section", ({ query, section }) => {
    expect(searchSections(query)).toContain(section);
  });

  it("resolves section ids and aliases sent by settings:navigate", () => {
    expect(resolveSection("updates")).toBe("updates");
    expect(resolveSection("replay")).toBe("capture");
    expect(resolveSection("groq")).toBe("transcription");
    expect(resolveSection("shortcuts")).toBe("hotkeys");
    expect(resolveSection("nope")).toBeNull();
    expect(resolveSection(null)).toBeNull();
  });
});
