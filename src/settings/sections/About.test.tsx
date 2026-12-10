// "Acerca de": version and build date, repository, license and notices.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ app: { info: vi.fn() } }));
const opener = vi.hoisted(() => ({ openExternal: vi.fn() }));
vi.mock("../../shared/api", () => api);
vi.mock("../parts", () => opener);

let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  vi.resetAllMocks();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function render() {
  const { AboutGroup } = await import("./About");
  await act(async () => root.render(<AboutGroup />));
}

describe("AboutGroup", () => {
  it("shows the name, the version and the build date", async () => {
    api.app.info.mockResolvedValue({ name: "Lightsper", version: "0.2.1", platform: "windows", debug: false, buildDate: "2026-12-10", windowsBuild: "" });
    await render();
    const text = host.textContent ?? "";
    expect(text).toContain("Acerca de");
    expect(text).toContain("Lightsper");
    expect(text).toContain("0.2.1");
    expect(text).toContain("2026-12-10");
  });

  it("opens the public repository", async () => {
    api.app.info.mockResolvedValue({ name: "Lightsper", version: "0.2.1", platform: "windows", debug: false, buildDate: "2026-12-10", windowsBuild: "" });
    opener.openExternal.mockResolvedValue(undefined);
    await render();
    const btn = Array.from(host.querySelectorAll("button")).find((b) => /repositorio/i.test(b.textContent ?? ""))!;
    await act(async () => btn.click());
    expect(opener.openExternal).toHaveBeenCalledWith("https://github.com/kazu00001/lightsper");
  });

  it("states the MIT license and lists the third-party components", async () => {
    api.app.info.mockResolvedValue({ name: "Lightsper", version: "0.2.1", platform: "windows", debug: false, buildDate: "2026-12-10", windowsBuild: "" });
    await render();
    const text = host.textContent ?? "";
    expect(text).toContain("MIT");
    for (const name of ["Tauri", "React", "Lucide", "whisper.cpp", "FFmpeg", "Big Shoulders Display", "Schibsted Grotesk"]) expect(text).toContain(name);
  });

  it("still renders when the app info cannot be read", async () => {
    api.app.info.mockRejectedValue(new Error("x"));
    await render();
    expect(host.textContent).toContain("Acerca de");
  });
});
