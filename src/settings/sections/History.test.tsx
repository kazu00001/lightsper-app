// Closing the transcript editor keeps what was typed.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  dictation: { historyUpdate: vi.fn(() => Promise.resolve(true)), historyDelete: vi.fn(() => Promise.resolve(true)) },
}));
vi.mock("../../shared/api", () => api);

let root: Root;
let host: HTMLDivElement;
const item = { id: "t1", text: "hola", createdAt: 0, durationMs: 1000, engine: "groq", sessionId: null };

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.dictation.historyUpdate.mockClear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function type(value: string) {
  const ta = host.querySelector("textarea")!;
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    setter.call(ta, value);
    ta.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

describe("TranscriptEditor", () => {
  it("saves unsaved text when it closes", async () => {
    const { TranscriptEditor } = await import("./History");
    const onSaved = vi.fn();
    const track = <T,>(p: Promise<T>) => p as Promise<T | undefined>;
    await act(async () => root.render(<TranscriptEditor item={item} track={track} onClose={() => {}} onSaved={onSaved} onDeleted={() => {}} />));
    await type("hola mundo");
    await act(async () => root.render(<></>));
    expect(api.dictation.historyUpdate).toHaveBeenCalledWith("t1", "hola mundo");
    expect(onSaved).toHaveBeenCalledWith("hola mundo");
  });

  it("saves nothing when the text did not change", async () => {
    const { TranscriptEditor } = await import("./History");
    const track = <T,>(p: Promise<T>) => p as Promise<T | undefined>;
    await act(async () => root.render(<TranscriptEditor item={item} track={track} onClose={() => {}} onSaved={() => {}} onDeleted={() => {}} />));
    await act(async () => root.render(<></>));
    expect(api.dictation.historyUpdate).not.toHaveBeenCalled();
  });
});
