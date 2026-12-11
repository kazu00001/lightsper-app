import { describe, expect, it } from "vitest";
import { dropPlan, type DropData } from "./drop";

function data(files: number, entries: Record<string, string> = {}): DropData {
  return {
    files: { length: files },
    getData: (type: string) => entries[type] ?? "",
  };
}

describe("dropPlan", () => {
  it("keeps dropped files, from Explorer or a browser, as files", () => {
    expect(dropPlan(data(2))).toEqual({ kind: "files" });
    // A browser image brings its address too: the file itself wins.
    expect(dropPlan(data(1, { "text/uri-list": "https://x.test/a.png" }))).toEqual({ kind: "files" });
  });

  it("keeps a dragged link as its address", () => {
    const list = "# comment\r\nhttps://example.com/page\r\nhttps://example.com/other";
    expect(dropPlan(data(0, { "text/uri-list": list, "text/plain": "Page title" }))).toEqual({
      kind: "text",
      text: "https://example.com/page",
    });
  });

  it("keeps dragged text as text", () => {
    expect(dropPlan(data(0, { "text/plain": "  hola mundo  " }))).toEqual({ kind: "text", text: "  hola mundo  " });
  });

  it("ignores a drop that carries nothing it can keep", () => {
    expect(dropPlan(data(0))).toBeNull();
    expect(dropPlan(data(0, { "text/plain": "   " }))).toBeNull();
  });
});
