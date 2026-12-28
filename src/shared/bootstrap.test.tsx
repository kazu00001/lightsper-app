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
const events = vi.hoisted(() => ({} as Record<string, (payload: unknown) => void>));
vi.mock("./rpc", () => ({
  on: (event: string, cb: (payload: unknown) => void) => {
    events[event] = cb;
    return () => {};
  },
  onSelf: () => () => {},
}));
vi.mock("@fontsource-variable/schibsted-grotesk", () => ({}));
vi.mock("@fontsource-variable/big-shoulders-display", () => ({}));

// The custom background's decode, as applyTheme reports it.
const theme = vi.hoisted(() => ({ decoded: Promise.resolve() as Promise<void> }));
vi.mock("./theme", () => ({ applyTheme: vi.fn(async () => ({ decoded: theme.decoded })) }));

const settings = { appearance: { customBackground: null } };

let host: HTMLDivElement;
beforeEach(() => {
  vi.clearAllMocks();
  theme.decoded = Promise.resolve();
  api.settingsApi.get.mockResolvedValue(settings);
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => setTimeout(() => cb(0), 0));
  host = document.createElement("div");
  host.id = "root";
  document.body.appendChild(host);
});
afterEach(async () => {
  // Every mount reports ready in the end. Wait for it here, or a test that
  // finishes sooner leaves its report to be counted by the next one.
  await vi.waitFor(() => expect(api.app.windowReady).toHaveBeenCalled());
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
    await vi.waitFor(() => expect(api.app.windowReady).toHaveBeenCalledTimes(1));
  });

  it("never holds a window hidden for slow fonts", async () => {
    Object.defineProperty(document, "fonts", { configurable: true, value: { ready: new Promise(() => {}), load: vi.fn() } });
    const { mount } = await import("./bootstrap");
    await mount(<p>hola</p>);
    await wait(400);
    expect(api.app.windowReady).toHaveBeenCalledTimes(1);
  });

  it("renders before the background image is decoded, and shows the window once it is", async () => {
    let decodedDone!: () => void;
    theme.decoded = new Promise<void>((r) => (decodedDone = r));
    const { mount } = await import("./bootstrap");
    await mount(<p>hola</p>);
    await wait(40);
    expect(host.textContent).toBe("hola");
    expect(api.app.windowReady).not.toHaveBeenCalled();
    decodedDone();
    await vi.waitFor(() => expect(api.app.windowReady).toHaveBeenCalledTimes(1));
  });

  it("never holds a window hidden for a slow image decode", async () => {
    theme.decoded = new Promise(() => {});
    const { mount } = await import("./bootstrap");
    await mount(<p>hola</p>);
    await wait(450);
    expect(api.app.windowReady).toHaveBeenCalledTimes(1);
  });

  it("shows a failure on a readable panel in the app's font, not loose text", async () => {
    api.settingsApi.get.mockRejectedValue(new Error("rpc down"));
    const { mount } = await import("./bootstrap");
    await mount(<p>hola</p>);
    await wait(10);
    const notice = host.querySelector<HTMLElement>("[role=alert]")!;
    expect(notice.textContent).toContain("Algo salió mal en esta ventana.");
    expect(notice.textContent).toContain("No se pudo leer la configuración.");
    expect(notice.style.background).toBe("var(--panel)");
    expect(notice.style.border).toBe("1px solid var(--panel-border)");
    expect(notice.style.fontFamily).toBe("var(--font)");
    expect(notice.style.color).toBe("var(--text)");
  });

  it("leaves scrolling passive (WebView2 already ignores Ctrl+wheel) and still blocks the zoom keys", async () => {
    const add = vi.spyOn(window, "addEventListener");
    const { mount } = await import("./bootstrap");
    await mount(<p>hola</p>);
    expect(add.mock.calls.map(([type]) => type)).not.toContain("wheel");
    for (const k of ["+", "-", "0"]) {
      const e = new KeyboardEvent("keydown", { key: k, ctrlKey: true, cancelable: true });
      window.dispatchEvent(e);
      expect(e.defaultPrevented).toBe(true);
    }
    add.mockRestore();
  });
});

describe("settings changes", () => {
  it("re-applies the theme when the power level changes", async () => {
    const { mount } = await import("./bootstrap");
    const { applyTheme } = await import("./theme");
    delete events["settings:changed"];
    await mount(<div />);
    // Until this window listens: a fixed wait is too short on a busy machine.
    await vi.waitFor(() => expect(events["settings:changed"]).toBeDefined());
    vi.mocked(applyTheme).mockClear();
    const next = { appearance: { customBackground: null, power: "light" } };
    events["settings:changed"](next);
    await vi.waitFor(() => expect(applyTheme).toHaveBeenCalledWith(next, expect.anything()));
  });
});
