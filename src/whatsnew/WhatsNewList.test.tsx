import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { RELEASES } from "./changelog";
import { formatReleaseDate, WhatsNewList } from "./WhatsNewList";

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
const click = (el: Element) => act(() => el.dispatchEvent(new MouseEvent("click", { bubbles: true })));
const dialog = () => document.body.querySelector<HTMLElement>(".wn-overlay [role=dialog]");

describe("WhatsNewList", () => {
  it("lists every version newest first, then the welcome", () => {
    expect(rows()).toEqual([...RELEASES.map((r) => `Versión ${r.version}`), "Bienvenida"]);
  });

  it("opens the card of a version over Settings and closes it", () => {
    const ver = [...host.querySelectorAll("button")].filter((b) => b.textContent === "Ver");
    expect(ver).toHaveLength(RELEASES.length + 1);
    click(ver[1]);
    expect(dialog()?.getAttribute("aria-label")).toBe(`Novedades de Lightsper ${RELEASES[1].version}`);
    click(dialog()!.querySelector("[aria-label=Cerrar]")!);
    expect(dialog()).toBeNull();
    click(ver[ver.length - 1]);
    expect(dialog()?.getAttribute("aria-label")).toBe("Bienvenida a Lightsper");
  });
});

describe("formatReleaseDate", () => {
  it("shows the day as written, without time-zone drift", () => {
    expect(formatReleaseDate("2026-12-08")).toMatch(/^8 dic\.? 2026$/);
    expect(formatReleaseDate("2026-11-01")).toMatch(/^1 nov\.? 2026$/);
  });
});
