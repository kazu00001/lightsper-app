import { act } from "react";
import { createRoot } from "react-dom/client";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { Bubble, COPIED_MS } from "./Bubble";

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
    expect(render({ leaving: true })).toMatch(/<div class="dw-bubble dw-bubble--error" data-leaving=""/);
    expect(render()).not.toContain("data-leaving");
  });

  it("offers the details of an error behind a button", () => {
    const error = { code: "offline", message: "Sin conexión.", detail: "dns error" };
    const closed = render({ error });
    expect(closed).toMatch(/<button[^>]*dw-bubble__text--btn[^>]*aria-expanded="false"[^>]*title="Ver detalles"/);
    expect(closed).toContain("Tocá para ver detalles");
    expect(closed).not.toContain("dns error");

    // Open: the detail sits next to the button, so selecting or scrolling it
    // doesn't close it.
    const open = render({ error, details: true });
    expect(open).toMatch(/<button[^>]*aria-expanded="true"[^>]*title="Ocultar detalles"/);
    // A visible way back: the hint says how to close them.
    expect(open).toContain("<span>Tocá para ocultar detalles</span>");
    expect(open).not.toContain("Tocá para ver detalles");
    expect(open).toMatch(/<\/button><span class="dw-detail">dns error<\/span>/);
  });

  it("is announced, since the folder window never takes focus", () => {
    // A real error interrupts; a result or a discard on purpose waits its turn.
    expect(render()).toMatch(/<div class="dw-bubble dw-bubble--error"[^>]* role="alert" aria-live="assertive"/);
    const done = render({ phase: "done", text: "hola", delivery: "none", error: null });
    expect(done).toMatch(/<div class="dw-bubble dw-bubble--done"[^>]* role="status" aria-live="polite"/);
    const discard = render({ error: { code: "discarded", message: "Descartaste la grabación de 0:12." } });
    expect(discard).toMatch(/<div class="dw-bubble dw-bubble--notice"[^>]* role="status" aria-live="polite"/);
  });

  // Copying leaves no other trace on screen: the chip confirms it for a
  // moment, keeping its width (both labels share one cell).
  it("confirms a copy on the chip, then goes back to the copy label", () => {
    (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    vi.useFakeTimers();
    const onCopy = vi.fn();
    const host = document.createElement("div");
    const root = createRoot(host);
    try {
      act(() =>
        root.render(
          <Bubble phase="done" text="hola" delivery="none" error={null} details={false} onToggleDetails={noop} onHold={noop} onCopy={onCopy} onRetry={noop} onSettings={noop} onDismiss={noop} />,
        ),
      );
      const chip = host.querySelector<HTMLButtonElement>(".dw-chip--swap")!;
      const visible = () => [...chip.querySelectorAll(".dw-chip__face")].filter((f) => f.getAttribute("aria-hidden") !== "true").map((f) => f.textContent?.trim());
      expect(chip.dataset.copied).toBe("false");
      expect(visible()).toEqual(["Copiar transcripción"]);

      act(() => chip.click());
      expect(onCopy).toHaveBeenCalledTimes(1);
      expect(chip.dataset.copied).toBe("true");
      expect(visible()).toEqual(["Copiado"]);

      act(() => vi.advanceTimersByTime(COPIED_MS));
      expect(chip.dataset.copied).toBe("false");
      expect(visible()).toEqual(["Copiar transcripción"]);
    } finally {
      act(() => root.unmount());
      vi.useRealTimers();
    }
  });

  // The pointer resting on the bubble keeps it up: Rust holds the auto-hide
  // until the pointer leaves, then closes the bubble a moment later.
  describe("holding it up", () => {
    // React derives pointerenter and pointerleave from pointerover and
    // pointerout across the bubble's edge, here to and from the page around it.
    const cross = (type: "pointerover" | "pointerout", el: Element) =>
      act(() => void el.dispatchEvent(new PointerEvent(type, { bubbles: true, relatedTarget: document.body })));

    /** A done bubble in the page; `show` renders it again, shown or fading out. */
    function mount(onHold: (on: boolean) => void) {
      (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
      const host = document.body.appendChild(document.createElement("div"));
      const root = createRoot(host);
      const show = (leaving: boolean) =>
        act(() =>
          root.render(
            <Bubble phase="done" leaving={leaving} text="hola" delivery="copied" error={null} details={false} onToggleDetails={noop} onHold={onHold} onCopy={noop} onRetry={noop} onSettings={noop} onDismiss={noop} />,
          ),
        );
      show(false);
      return {
        bubble: () => host.querySelector(".dw-bubble")!,
        show,
        unmount: () => {
          act(() => root.unmount());
          host.remove();
        },
      };
    }

    it("holds while the pointer rests on it and lets go when it leaves", () => {
      const onHold = vi.fn();
      const b = mount(onHold);
      try {
        cross("pointerover", b.bubble());
        expect(onHold.mock.calls).toEqual([[true]]);
        cross("pointerout", b.bubble());
        expect(onHold.mock.calls).toEqual([[true], [false]]);
      } finally {
        b.unmount();
      }
    });

    // A fading bubble stops taking the pointer, so the pointer that just
    // pressed "Reintentar" or "Deshacer" leaves it. Letting go then would close
    // the next result about 2.5 s later instead of after its own time.
    it("reports nothing while it fades out, so the next result keeps its time", () => {
      const onHold = vi.fn();
      const b = mount(onHold);
      try {
        cross("pointerover", b.bubble());
        b.show(true);
        cross("pointerout", b.bubble());
        cross("pointerover", b.bubble());
        expect(onHold.mock.calls).toEqual([[true]]);
      } finally {
        b.unmount();
      }
    });
  });
});
