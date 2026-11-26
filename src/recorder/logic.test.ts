import { describe, expect, it } from "vitest";
import { canSave, extOf, fileName, isMediaPath } from "./logic";

describe("recorder files", () => {
  it("accepts the audio formats the spec lists", () => {
    for (const p of ["a.wav", "b.MP3", "c.ogg", "d.flac", "e.webm", "f.m4a", "C:\\voz\\nota.opus"]) {
      expect(isMediaPath(p)).toBe(true);
    }
  });
  it("rejects other files", () => {
    expect(isMediaPath("doc.pdf")).toBe(false);
    expect(isMediaPath("noext")).toBe(false);
    expect(isMediaPath(".wav")).toBe(false);
  });
  it("extracts names and extensions from Windows and POSIX paths", () => {
    expect(fileName("C:\\Users\\a\\voz.wav")).toBe("voz.wav");
    expect(fileName("/tmp/x/y.mp3")).toBe("y.mp3");
    expect(extOf("C:\\a.b\\clip.M4A")).toBe("m4a");
  });
});

describe("canSave", () => {
  it("needs a real, non-empty change", () => {
    expect(canSave("hola", "hola ")).toBe(false);
    expect(canSave("hola", "  ")).toBe(false);
    expect(canSave("hola", "hola mundo")).toBe(true);
  });
});
