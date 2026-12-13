import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RELEASES } from "./changelog";
import { formatReleaseDate, WhatsNewList } from "./WhatsNewList";
import { EXIT_MS } from "./WhatsNewOverlay";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  act(() => root.render(<WhatsNewList />));
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const rows = () => [...host.querySelectorAll(".ct-row__label")].map((e) => e.textContent);
const button = (name: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === name);
const click = (el: Element) => act(() => el.dispatchEvent(new MouseEvent("click", { bubbles: true })));
const dialog = () => document.body.querySelector<HTMLElement>(".wn-overlay [role=dialog]");

describe("WhatsNewList", () => {
  it("shows the three newest versions, the rest behind one control, then the welcome", () => {
    const older = RELEASES.length - 3;
    expect(rows()).toEqual([...RELEASES.slice(0, 3).map((r) => `Versión ${r.version}`), "Bienvenida"]);
    const more = button(`Ver ${older} versiones anteriores`);
    expect(more?.getAttribute("aria-expanded")).toBe("false");
    click(more!);
    expect(rows()).toEqual([...RELEASES.map((r) => `Versión ${r.version}`), "Bienvenida"]);
    expect(button("Mostrar menos")?.getAttribute("aria-expanded")).toBe("true");
    click(button("Mostrar menos")!);
    expect(rows()).toHaveLength(4);
  });

  it("opens the card of a version over Settings and closes it", () => {
    click(button(`Ver ${RELEASES.length - 3} versiones anteriores`)!);
    const ver = [...host.querySelectorAll("button")].filter((b) => b.textContent === "Ver");
    expect(ver).toHaveLength(RELEASES.length + 1);
    click(ver[1]);
    expect(dialog()?.getAttribute("aria-label")).toBe(`Novedades de Lightsper ${RELEASES[1].version}`);
    click(dialog()!.querySelector("[aria-label=Cerrar]")!);
    expect(dialog()).toBeNull();
    click(ver[ver.length - 1]);
    expect(dialog()?.getAttribute("aria-label")).toBe("Bienvenida a Lightsper");
  });

  it("names each Ver after the card it opens, starting with its visible text", () => {
    click(button(`Ver ${RELEASES.length - 3} versiones anteriores`)!);
    const ver = [...host.querySelectorAll("button")].filter((b) => b.textContent === "Ver");
    expect(ver.map((b) => b.getAttribute("aria-label"))).toEqual([
      ...RELEASES.map((r) => `Ver novedades de la versión ${r.version}`),
      "Ver la bienvenida",
    ]);
  });

  it("gives focus back to the Ver that opened the card", () => {
    const ver = [...host.querySelectorAll<HTMLButtonElement>("button")].filter((b) => b.textContent === "Ver");
    act(() => ver[0].focus());
    click(ver[0]);
    expect(document.activeElement?.classList.contains("wn-next")).toBe(true);
    click(dialog()!.querySelector("[aria-label=Cerrar]")!);
    expect(dialog()).toBeNull();
    expect(document.activeElement).toBe(ver[0]);
  });

  it("plays the exit before the card goes, unless motion is reduced", () => {
    const original = window.matchMedia;
    vi.useFakeTimers();
    try {
      let reduce = false;
      window.matchMedia = ((q: string) => ({ matches: reduce && q.includes("reduce") })) as unknown as typeof window.matchMedia;
      const ver = [...host.querySelectorAll("button")].filter((b) => b.textContent === "Ver");
      click(ver[0]);
      const close = dialog()!.querySelector("[aria-label=Cerrar]")!;
      click(close);
      click(close);
      const overlay = document.body.querySelector(".wn-overlay");
      expect(overlay?.classList.contains("is-leaving")).toBe(true);
      act(() => void vi.advanceTimersByTime(EXIT_MS - 1));
      expect(dialog()).not.toBeNull();
      act(() => void vi.advanceTimersByTime(1));
      expect(dialog()).toBeNull();

      reduce = true;
      click(ver[0]);
      click(dialog()!.querySelector("[aria-label=Cerrar]")!);
      expect(dialog()).toBeNull();
    } finally {
      vi.useRealTimers();
      window.matchMedia = original;
    }
  });
});

describe("formatReleaseDate", () => {
  it("shows the day as written, without time-zone drift", () => {
    expect(formatReleaseDate("2026-12-08")).toMatch(/^8 dic\.? 2026$/);
    expect(formatReleaseDate("2026-11-01")).toMatch(/^1 nov\.? 2026$/);
  });
});
