// mount(): when a window reports ready (Rust shows it then), and the
// browser behaviors it turns off.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  app: {
    windowReady: vi.fn(() => Promise.resolve(true)),
    pong: vi.fn(() => Promise.resolve(true)),
    clientLog: vi.fn(() => Promise.resolve(true)),
  },
  settingsApi: { get: vi.fn(), update: vi.fn() },
}));
vi.mock("./api", () => api);
vi.mock("./rpc", () => ({ on: () => () => {}, onSelf: () => () => {} }));
vi.mock("@fontsource-variable/schibsted-grotesk", () => ({}));
vi.mock("@fontsource-variable/big-shoulders-display", () => ({}));

const settings = { appearance: { customBackground: null } };

let host: HTMLDivElement;
beforeEach(() => {
  vi.clearAllMocks();
  api.settingsApi.get.mockResolvedValue(settings);
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0));
  host = document.createElement("div");
  host.id = "root";
  document.body.appendChild(host);
});
afterEach(() => {
  host.remove();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, "fonts");
});

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

describe("mount", () => {
  it("reports ready only once the fonts have loaded, so text never swaps after showing", async () => {
    let fontsDone!: () => void;
    const ready = new Promise<void>((r) => (fontsDone = r));
    Object.defineProperty(document, "fonts", { configurable: true, value: { ready, load: vi.fn() } });
    const { mount } = await import("./bootstrap");
    await mount(<p>hola</p>);
    await wait(40);
    expect(api.app.windowReady).not.toHaveBeenCalled();
    fontsDone();
    await wait(10);
    expect(api.app.windowReady).toHaveBeenCalledTimes(1);
  });

  it("never holds a window hidden for slow fonts", async () => {
    Object.defineProperty(document, "fonts", { configurable: true, value: { ready: new Promise(() => {}), load: vi.fn() } });
    const { mount } = await import("./bootstrap");
    await mount(<p>hola</p>);
    await wait(400);
    expect(api.app.windowReady).toHaveBeenCalledTimes(1);
  });
});
