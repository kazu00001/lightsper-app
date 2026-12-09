import { describe, expect, it } from "vitest";
import { GROUPS, LIST_GROUPS, SECTIONS, resolveSection, searchSections } from "./sections";

describe("settings sections model", () => {
  it("groups sections exactly as the spec: Preferencias, Tu espacio, Aplicación", () => {
    expect(GROUPS.map((g) => g.title)).toEqual(["Preferencias", "Tu espacio", "Aplicación"]);
    const byGroup = (g: string) => SECTIONS.filter((s) => s.group === g).map((s) => s.id);
    expect(byGroup("prefs")).toEqual(["transcription", "appearance", "hotkeys", "capture", "sounds", "extras"]);
    expect(byGroup("space")).toEqual(["dictionary", "history", "clipboard"]);
    expect(byGroup("app")).toEqual(["app", "updates", "diagnostics"]);
  });

  it("keeps Tu espacio out of the main list, docked at the bottom of the sidebar", () => {
    expect(LIST_GROUPS.map((g) => g.id)).toEqual(["prefs", "app"]);
    expect(GROUPS.find((g) => g.id === "space")?.dock).toBe(true);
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

  it("resolves section ids and aliases sent by settings:navigate", () => {
    expect(resolveSection("updates")).toBe("updates");
    expect(resolveSection("replay")).toBe("capture");
    expect(resolveSection("groq")).toBe("transcription");
    expect(resolveSection("shortcuts")).toBe("hotkeys");
    expect(resolveSection("nope")).toBeNull();
    expect(resolveSection(null)).toBeNull();
  });
});
