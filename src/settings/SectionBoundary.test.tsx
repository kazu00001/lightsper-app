// A section that crashes shows a notice in its own pane; the rest of the
// window (the sidebar) keeps working, and the section can be tried again.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { SectionBoundary } from "./SectionBoundary";

let root: Root;
let host: HTMLDivElement;
let broken = true;
const report = vi.fn();

function Flaky() {
  if (broken) throw new Error("boom");
  return <p data-ok>Sección lista</p>;
}

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  broken = true;
  report.mockClear();
  vi.spyOn(console, "error").mockImplementation(() => {});
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
});

async function show() {
  await act(async () =>
    root.render(
      <>
        <nav data-side>Secciones</nav>
        <SectionBoundary onError={report}>
          <Flaky />
        </SectionBoundary>
      </>,
    ),
  );
}

describe("SectionBoundary", () => {
  it("keeps the rest of the window and says the section failed", async () => {
    await show();
    expect(host.querySelector("[data-side]")).not.toBeNull();
    const alert = host.querySelector("[role='alert']")!;
    expect(alert.textContent).toContain("Esta sección no se pudo mostrar");
    expect(report).toHaveBeenCalledTimes(1);
    expect(report.mock.calls[0][0]).toContain("boom");
  });

  it("shows the section again after Reintentar once it works", async () => {
    await show();
    broken = false;
    const retry = [...host.querySelectorAll("button")].find((b) => b.textContent?.includes("Reintentar"))!;
    await act(async () => retry.click());
    expect(host.querySelector("[data-ok]")).not.toBeNull();
    expect(host.querySelector("[role='alert']")).toBeNull();
  });
});
