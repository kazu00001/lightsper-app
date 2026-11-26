import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createAutosave, mergePatch } from "./autosave";

type Patch = Record<string, unknown>;

function deferred() {
  let resolve!: () => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function flushMicrotasks() {
  for (let i = 0; i < 5; i++) await Promise.resolve();
}

describe("autosave", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("starts as saved (everything is already persisted)", () => {
    const a = createAutosave<Patch>({ save: async () => {}, onState: () => {} });
    expect(a.state()).toBe("saved");
  });

  it("shows saving immediately for an instant change and saved after the minimum time", async () => {
    const states: string[] = [];
    const save = vi.fn(async () => {});
    const a = createAutosave<Patch>({ save, minSavingMs: 300, onState: (s) => states.push(s) });
    a.schedule({ x: 1 });
    expect(a.state()).toBe("saving");
    await flushMicrotasks();
    expect(save).toHaveBeenCalledWith({ x: 1 });
    expect(a.state()).toBe("saving"); // still within the minimum display time
    await vi.advanceTimersByTimeAsync(300);
    expect(a.state()).toBe("saved");
    expect(states).toEqual(["saving", "saved"]);
  });

  it("debounces typed changes and merges them into one save", async () => {
    const save = vi.fn(async () => {});
    const a = createAutosave<Patch>({ save, minSavingMs: 0, onState: () => {} });
    a.schedule({ a: { b: 1 } }, 400);
    await vi.advanceTimersByTimeAsync(200);
    a.schedule({ a: { c: 2 } }, 400);
    expect(a.state()).toBe("saving");
    await vi.advanceTimersByTimeAsync(399);
    expect(save).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith({ a: { b: 1, c: 2 } });
  });

  it("serializes saves so a later change never lands before an earlier one", async () => {
    const first = deferred();
    const calls: Patch[] = [];
    const save = vi.fn((p: Patch) => {
      calls.push(p);
      return calls.length === 1 ? first.promise : Promise.resolve();
    });
    const a = createAutosave<Patch>({ save, minSavingMs: 0, onState: () => {} });
    a.schedule({ v: 1 });
    await flushMicrotasks();
    a.schedule({ v: 2 });
    await flushMicrotasks();
    expect(calls).toEqual([{ v: 1 }]);
    first.resolve();
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toEqual([{ v: 1 }, { v: 2 }]);
    await vi.advanceTimersByTimeAsync(0);
    expect(a.state()).toBe("saved");
  });

  it("reports an error with its message and recovers on the next good save", async () => {
    let fail = true;
    const save = vi.fn(async () => {
      if (fail) throw new Error("Disco lleno");
    });
    const a = createAutosave<Patch>({ save, minSavingMs: 0, onState: () => {} });
    a.schedule({ x: 1 });
    await vi.advanceTimersByTimeAsync(0);
    expect(a.state()).toBe("error");
    expect(a.error()).toBe("Disco lleno");
    fail = false;
    a.schedule({ x: 2 });
    await vi.advanceTimersByTimeAsync(0);
    expect(a.state()).toBe("saved");
    expect(a.error()).toBeNull();
  });

  it("flush sends a pending debounced change right away", async () => {
    const save = vi.fn(async () => {});
    const a = createAutosave<Patch>({ save, minSavingMs: 0, onState: () => {} });
    a.schedule({ q: "hola" }, 1000);
    a.flush();
    await flushMicrotasks();
    expect(save).toHaveBeenCalledWith({ q: "hola" });
  });

  it("mergePatch merges nested objects and lets later scalars and arrays win", () => {
    expect(mergePatch({ a: { b: 1, c: [1] }, d: 1 }, { a: { c: [2] }, d: null })).toEqual({ a: { b: 1, c: [2] }, d: null });
  });
});
