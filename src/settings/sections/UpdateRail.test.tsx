// Actualizaciones: installing a version shows one rail of light from the
// current version to the new one, with the three real stages under it.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { UpdateState } from "../../shared/types";
import { railValue, UpdateRail } from "./UpdateRail";

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const st = (phase: UpdateState["phase"], progress: number | null = null) =>
  ({ phase, currentVersion: "0.5.10", version: "0.6.0", progress, notes: null, date: null, error: null, checkedAt: null }) as unknown as UpdateState;
const render = (s: UpdateState) => act(() => root.render(<UpdateRail st={s} />));
const stages = () => [...host.querySelectorAll(".upd-rail__stage")].map((e) => [e.textContent, e.className.replace("upd-rail__stage", "").trim()]);

describe("UpdateRail", () => {
  it("fills most of the rail with the download, then verifying and installing", () => {
    expect(railValue(st("downloading", 0))).toBeCloseTo(0.04);
    expect(railValue(st("downloading", 1))).toBeCloseTo(0.7);
    expect(railValue(st("verifying"))).toBeCloseTo(0.82);
    expect(railValue(st("installing"))).toBeCloseTo(0.94);
  });

  it("goes from the current version to the new one and says the stage it is in", () => {
    render(st("downloading", 0.5));
    expect(host.querySelector(".upd-rail__from")?.textContent).toBe("v0.5.10");
    expect(host.querySelector(".upd-rail__to")?.textContent).toBe("v0.6.0");
    const bar = host.querySelector('[role="progressbar"]')!;
    expect(bar.getAttribute("aria-valuenow")).toBe("37");
    expect(host.querySelector(".upd-rail__now")?.textContent).toBe("Descargando · 50 %");
    expect(stages()).toEqual([
      ["Descargar", "is-current"],
      ["Verificar", ""],
      ["Instalar", ""],
    ]);
    expect(host.querySelector(".stepper")).toBeNull();
  });

  it("draws the light and its head as one object that grows, so they never part", () => {
    render(st("downloading", 0.5));
    const track = host.querySelector('[role="progressbar"]')!;
    const fill = host.querySelector<HTMLElement>(".upd-rail__fill")!;
    // The head is the light's own end, not a second element moved apart.
    expect(track.children).toHaveLength(1);
    expect(host.querySelector(".upd-rail__head")).toBeNull();
    // It grows (keeping its rounded end round) instead of being squashed.
    expect(fill.style.width).toBe("37%");
    expect(fill.style.transform).toBe("");
  });

  it("marks what is done and says the app will restart while installing", () => {
    render(st("installing"));
    expect(stages().map((s) => s[1])).toEqual(["is-done", "is-done", "is-current"]);
    expect(host.querySelector(".upd-rail__now")?.textContent).toBe("Instalando · Lightsper se reinicia sola");
  });
});
