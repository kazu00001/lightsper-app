// @vitest-environment jsdom
// A section can send the user to another one (a link such as "Ir a
// Transcripción"); the settings window listens and switches.

import { describe, expect, it, vi } from "vitest";
import { goToSection, onGoToSection } from "./nav";

describe("section links", () => {
  it("tells every listener which section to open, until it stops listening", () => {
    const seen = vi.fn();
    const stop = onGoToSection(seen);
    goToSection("hotkeys");
    expect(seen).toHaveBeenCalledWith("hotkeys");
    stop();
    goToSection("transcription");
    expect(seen).toHaveBeenCalledTimes(1);
  });
});
