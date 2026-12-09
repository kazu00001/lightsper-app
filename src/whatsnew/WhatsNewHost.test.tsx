import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { WhatsNewHost } from "./WhatsNewHost";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

/** A fake Rust pending slot: taken once, like `app.takePendingWhatsNew`. */
function slot(initial: string | null) {
  let pending = initial;
  let notify = () => {};
  return {
    take: async () => {
      const t = pending;
      pending = null;
      return t;
    },
    subscribe: (cb: () => void) => {
      notify = cb;
      return () => {
        notify = () => {};
      };
    },
    push: (t: string) => {
      pending = t;
      notify();
    },
  };
}

const flush = () => act(async () => {});
const dialog = () => document.body.querySelector<HTMLElement>(".wn-overlay [role=dialog]");
const click = (el: Element) => act(() => el.dispatchEvent(new MouseEvent("click", { bubbles: true })));

describe("WhatsNewHost", () => {
  it("shows the pending card over Settings when it opens, once", async () => {
    const s = slot("0.1.8");
    act(() => root.render(<WhatsNewHost take={s.take} subscribe={s.subscribe} />));
    await flush();
    expect(dialog()?.getAttribute("aria-label")).toBe("Novedades de Lightsper 0.1.8");
    click(dialog()!.querySelector("[aria-label=Cerrar]")!);
    expect(dialog()).toBeNull();
    expect(await s.take()).toBeNull();
  });

  it("shows nothing when no card is pending", async () => {
    const s = slot(null);
    act(() => root.render(<WhatsNewHost take={s.take} subscribe={s.subscribe} />));
    await flush();
    expect(dialog()).toBeNull();
  });

  it("takes a card that arrives while Settings is already open", async () => {
    const s = slot(null);
    act(() => root.render(<WhatsNewHost take={s.take} subscribe={s.subscribe} />));
    await flush();
    act(() => s.push("welcome"));
    await flush();
    expect(dialog()?.getAttribute("aria-label")).toBe("Bienvenida a Lightsper");
  });

  it("ignores a version without cards", async () => {
    const s = slot("9.9.9");
    act(() => root.render(<WhatsNewHost take={s.take} subscribe={s.subscribe} />));
    await flush();
    expect(dialog()).toBeNull();
  });
});
