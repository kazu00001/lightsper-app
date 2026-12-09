// Trimmer readouts keep their width while the time changes.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  call: vi.fn((_module: string, method: string) =>
    method === "probe" ? Promise.resolve({ durationMs: 75_000, width: 1280, height: 720, hasAudio: true }) : Promise.resolve(true),
  ),
  on: () => () => {},
}));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (p: string) => `asset://${p}` }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ close: () => Promise.resolve() }) }));

let root: Root;
let host: HTMLDivElement;

beforeEach(async () => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  const { Trimmer } = await import("./Trimmer");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<Trimmer path="C:\\v\\clip.mp4" />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("Trimmer readouts", () => {
  it("show every digit in a fixed-width cell", () => {
    const time = host.querySelector(".tr__time")!;
    expect(time.textContent).toBe("0:00.0 / 1:15.0");
    expect(time.querySelectorAll(".ct-dg")).toHaveLength(8);
    expect(host.querySelector(".tr__len")!.querySelectorAll(".ct-dg")).toHaveLength(4);
  });

  it("keep each mark's digits in one grid item", () => {
    const marks = [...host.querySelectorAll(".tr__mark")];
    expect(marks.map((m) => m.textContent)).toEqual(["0:00.0", "1:15.0"]);
    for (const m of marks) {
      expect(m.childNodes).toHaveLength(1);
      expect(m.querySelectorAll(".ct-dg")).toHaveLength(4);
    }
  });
});
