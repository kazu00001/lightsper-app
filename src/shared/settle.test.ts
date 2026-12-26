// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fontsLoaded, settleWithin } from "./settle";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  Reflect.deleteProperty(document, "fonts");
});

/** A promise plus its resolve/reject, to settle it from the test. */
function deferred() {
  let resolve!: () => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** Whether `p` has settled after the pending microtasks ran. */
async function settled(p: Promise<unknown>): Promise<boolean> {
  let done = false;
  void p.then(() => (done = true));
  await vi.advanceTimersByTimeAsync(0);
  return done;
}

describe("settleWithin", () => {
  it("resolves as soon as the promise settles", async () => {
    const d = deferred();
    const p = settleWithin(d.promise, 300);
    expect(await settled(p)).toBe(false);
    d.resolve();
    expect(await settled(p)).toBe(true);
  });

  it("never rejects: a failure counts as settled", async () => {
    const d = deferred();
    const p = settleWithin(d.promise, 300);
    d.reject(new Error("decode failed"));
    expect(await settled(p)).toBe(true);
  });

  it("stops waiting after the cap", async () => {
    const p = settleWithin(new Promise(() => {}), 300);
    await vi.advanceTimersByTimeAsync(299);
    expect(await settled(p)).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(await settled(p)).toBe(true);
  });
});

describe("fontsLoaded", () => {
  it("resolves at once where the page has no font loading API", async () => {
    expect(await settled(fontsLoaded(250))).toBe(true);
  });

  it("waits for every font, or for one face when named", async () => {
    const ready = deferred();
    const face = deferred();
    const load = vi.fn(() => face.promise);
    Object.defineProperty(document, "fonts", { configurable: true, value: { ready: ready.promise, load } });

    const all = fontsLoaded(250);
    const one = fontsLoaded(250, '600 14.5px "Schibsted Grotesk Variable"');
    expect(load).toHaveBeenCalledWith('600 14.5px "Schibsted Grotesk Variable"');
    expect(await settled(all)).toBe(false);
    expect(await settled(one)).toBe(false);
    face.resolve();
    expect(await settled(one)).toBe(true);
    expect(await settled(all)).toBe(false);
    ready.resolve();
    expect(await settled(all)).toBe(true);
  });
});
