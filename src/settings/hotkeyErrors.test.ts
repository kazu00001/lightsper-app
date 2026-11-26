import { describe, expect, it } from "vitest";
import { HOTKEY_ERROR_CODES, hotkeyErrorText } from "./hotkeyErrors";

describe("hotkey error messages", () => {
  it("explains each check code in Spanish with what to do", () => {
    expect(hotkeyErrorText({ code: "reserved_escape", message: "" })).toBe("Escape queda reservado para salir. Elegí otra tecla.");
    expect(hotkeyErrorText({ code: "needs_modifier", message: "" })).toBe("Agregá Ctrl, Alt o Win para no bloquear la escritura.");
    expect(hotkeyErrorText({ code: "invalid", message: "" })).toBe("Esa combinación no es válida. Probá con otra.");
    expect(hotkeyErrorText({ code: "busy_recording", message: "" })).toBe("Terminá la grabación para cambiar los atajos.");
    expect(hotkeyErrorText({ code: "missing_key", message: "" })).toBe("Esa tecla no existe en tu teclado. Elegí otra.");
    expect(hotkeyErrorText({ code: "in_use", message: "" })).toBe("Otra app ya usa ese atajo. Elegí otra combinación.");
  });

  it("keeps the action named by the core for duplicates", () => {
    expect(hotkeyErrorText({ code: "duplicate", message: "Ya lo usa el atajo de captura de imagen." })).toBe(
      "Ya lo usa el atajo de captura de imagen. Elegí otra combinación.",
    );
    expect(hotkeyErrorText({ code: "duplicate", message: "" })).toBe(
      "Ese atajo ya lo usa otra función de CaptionTool. Elegí otra combinación.",
    );
  });

  it("falls back to the core message, then to a generic one", () => {
    expect(hotkeyErrorText({ code: "weird", message: "Algo raro pasó." })).toBe("Algo raro pasó.");
    expect(hotkeyErrorText({ code: "weird", message: "" })).toBe("No se pudo guardar el atajo. Probá de nuevo.");
    expect(hotkeyErrorText(null)).toBe("");
  });

  it("has English text for the onboarding", () => {
    expect(hotkeyErrorText({ code: "in_use", message: "Otra app ya usa ese atajo." }, "en")).toBe(
      "Another app already uses that shortcut. Pick another combination.",
    );
    expect(hotkeyErrorText({ code: "duplicate", message: "Ya lo usa el atajo de captura de imagen." }, "en")).toBe(
      "Another CaptionTool shortcut already uses it. Pick another combination.",
    );
    expect(hotkeyErrorText({ code: "weird", message: "x" }, "en")).toBe("Couldn't save the shortcut. Try again.");
  });

  it("covers every code the core emits", () => {
    expect([...HOTKEY_ERROR_CODES].sort()).toEqual(
      ["busy_recording", "duplicate", "in_use", "invalid", "missing_key", "needs_modifier", "reserved_escape"].sort(),
    );
  });
});
