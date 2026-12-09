import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Bubble } from "./Bubble";

const noop = () => {};
const render = (over: Partial<Parameters<typeof Bubble>[0]> = {}) =>
  renderToStaticMarkup(
    <Bubble
      phase="error"
      text={null}
      delivery={null}
      error={{ code: "offline", message: "Sin conexión." }}
      details={false}
      onToggleDetails={noop}
      onHold={noop}
      onCopy={noop}
      onRetry={noop}
      onSettings={noop}
      onDismiss={noop}
      {...over}
    />,
  );

describe("Bubble", () => {
  it("shows the transcript with its copy button when done", () => {
    const html = render({ phase: "done", text: "hola  mundo", delivery: "copied", error: null });
    expect(html).toContain("dw-bubble--done");
    expect(html).toContain("<strong>hola mundo</strong>");
    expect(html).toContain("Copiar transcripción");
  });

  it("shows an error without details as a plain message", () => {
    const html = render({ error: { code: "groq_key_missing", message: "Falta la clave." } });
    expect(html).toContain("<strong>Falta la clave.</strong>");
    expect(html).not.toContain("dw-bubble__text--btn");
    expect(html).not.toContain("detalles");
    expect(html).not.toContain("Sin más detalles");
  });

  it("offers to undo a discard in the calm style, not as an error", () => {
    const html = render({ error: { code: "discarded", message: "Descartaste la grabación de 0:12." } });
    expect(html).toContain("dw-bubble--notice");
    expect(html).not.toContain("dw-bubble--error");
    expect(html).toContain("Deshacer");
  });

  it("marks the bubble while it fades out with the folder", () => {
    expect(render({ leaving: true })).toMatch(/<div class="dw-bubble dw-bubble--error" data-leaving="">/);
    expect(render()).not.toContain("data-leaving");
  });

  it("offers the details of an error behind a button", () => {
    const error = { code: "offline", message: "Sin conexión.", detail: "dns error" };
    const closed = render({ error });
    expect(closed).toMatch(/<button[^>]*dw-bubble__text--btn[^>]*title="Ver detalles"/);
    expect(closed).toContain("Tocá para ver detalles");
    expect(closed).not.toContain("dns error");

    // Open: the detail sits next to the button, so selecting or scrolling it
    // doesn't close it.
    const open = render({ error, details: true });
    expect(open).toMatch(/<button[^>]*title="Ocultar detalles"/);
    expect(open).not.toContain("Tocá para ver detalles");
    expect(open).toMatch(/<\/button><span class="dw-detail">dns error<\/span>/);
  });
});
