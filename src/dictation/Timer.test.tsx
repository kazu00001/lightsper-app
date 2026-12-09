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

  it("reserves nothing once the recording is over", () => {
    const html = render({ phase: "transcribing", face: "transcribing" });
    expect(html).not.toContain("dw-timer--ghost");
    expect(html).toContain("Transcribiendo…");
  });
});
