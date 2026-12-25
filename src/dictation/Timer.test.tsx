import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Timer } from "./Timer";

const noop = () => {};
const render = (over: Partial<Parameters<typeof Timer>[0]> = {}) =>
  renderToStaticMarkup(
    <Timer phase="recording" face="clock" elapsedMs={5000} muted={false} onDiscard={noop} {...over} />,
  );

// The bubble window is sized to its content and re-anchored on every size
// change: a tag that appears by changing the size makes the whole bubble jump.
describe("Timer", () => {
  it("keeps both status tags mounted while capturing, shown only when on", () => {
    const html = render({ muted: true });
    expect(html).toMatch(/class="dw-timer__tag" data-on="false"[^>]*>En pausa/);
    expect(html).toMatch(/class="dw-timer__tag" data-on="true"[^>]*>Silenciado/);
  });

  it("reserves the same space whether or not the mic is muted", () => {
    const ghost = (html: string) => html.match(/<div class="dw-timer dw-timer--ghost"[\s\S]*?<\/div>/)?.[0];
    const off = ghost(render({ muted: false }));
    const on = ghost(render({ muted: true }));
    expect(off).toBeDefined();
    expect(off).toBe(on);
    expect(off).toContain("Silenciado");
    expect(off).toContain("En pausa");
  });

  // The pill fades out after a transcription with the face it had: its style
  // follows the face (not the phase) and it keeps its X, so it neither
  // changes font nor shrinks on the way out.
  it("keeps the transcribing face and its X while it fades out", () => {
    for (const phase of ["done", "error", "idle"] as const) {
      const html = render({ phase, face: "transcribing" });
      expect(html).toMatch(/<div class="dw-timer" data-phase="[a-z]+" data-face="transcribing">/);
      expect(html).toContain('aria-label="Descartar"');
    }
  });

  // Keeping the reserve through transcribing stops the keys from sliding while
  // they retract; keeping it at idle means the hidden window already has the
  // capture size when the hotkey shows it.
  it("keeps the reserve while transcribing and at idle", () => {
    const html = render({ phase: "transcribing", face: "transcribing" });
    expect(html).toContain("dw-timer--ghost");
    expect(html).toContain("Transcribiendo…");
    expect(render({ phase: "idle" })).toContain("dw-timer--ghost");
  });

  it("reserves nothing once the session ended", () => {
    expect(render({ phase: "done", face: "transcribing" })).not.toContain("dw-timer--ghost");
    expect(render({ phase: "error" })).not.toContain("dw-timer--ghost");
  });

  it("reserves at idle exactly what a fresh recording needs", () => {
    const ghost = (html: string) => html.match(/<div class="dw-timer dw-timer--ghost"[\s\S]*?<\/div>/)?.[0];
    const idle = ghost(render({ phase: "idle", elapsedMs: 83_000 }));
    expect(idle).toBeDefined();
    expect(idle).toBe(ghost(render({ phase: "recording", elapsedMs: 0 })));
  });

  // The face is its own element, keyed on the face, so switching to
  // "Transcribiendo…" rises the new text in instead of swapping it in place.
  it("wraps the visible face so a face change enters on its own", () => {
    expect(render()).toMatch(/<div class="dw-timer" data-phase="recording" data-face="clock"><span class="dw-timer__face"><span class="dw-timer__time">/);
    expect(render({ phase: "transcribing", face: "transcribing" })).toMatch(/data-face="transcribing"><span class="dw-timer__face"><span>Transcribiendo…<\/span><\/span>/);
  });

  it("gives the small discard X a 24 px hit area", async () => {
    const fs = (await import(/* @vite-ignore */ "node:fs" as string)) as { readFileSync: (p: string, enc: string) => string };
    const css = fs.readFileSync(`${(import.meta as unknown as { dirname: string }).dirname}/dictation.css`, "utf8").replace(/\r/g, "");
    // 20 px drawn, 2 px more on every side for the pointer.
    expect(css).toMatch(/\.dw-x--s \{[^}]*position: relative;[^}]*width: 20px;/);
    expect(css).toMatch(/\.dw-x--s::after \{[^}]*inset: -2px;/);
  });

  // Owner rule: no coloured status dots. The time's colour and the
  // "En pausa" / "Silenciado" tags already show the state.
  it("shows no status dot while recording or paused", () => {
    expect(render()).not.toContain("dw-timer__dot");
    expect(render({ phase: "paused" })).not.toContain("dw-timer__dot");
  });
});
