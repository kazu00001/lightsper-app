import { describe, expect, it } from "vitest";
import { cssColor, inkFor, kindLabel, linkParts, metaLine, previewText } from "./display";
import { moveSelection, nextFilter, FILTERS } from "./nav";
import { revealScrollTop, rowAlignedScrollTop, visibleRange } from "./virtual";
import type { ClipRow } from "./types";

function row(p: Partial<ClipRow>): ClipRow {
  return {
    id: "1",
    kind: "text",
    text: "hola",
    paths: [],
    thumbUrl: null,
    createdAt: 0,
    lastUsedAt: 0,
    pinned: false,
    sourceApp: null,
    sizeBytes: 0,
    width: null,
    height: null,
    transcript: null,
    textKind: "plain",
    truncated: false,
    sourceTitle: null,
    ...p,
  };
}

describe("virtual list window", () => {
  it("renders only the visible rows plus overscan", () => {
    const r = visibleRange({ scrollTop: 0, viewport: 300, rowHeight: 60, count: 1000, overscan: 2 });
    expect(r).toEqual({ start: 0, end: 7, offset: 0, total: 60_000 });
    const mid = visibleRange({ scrollTop: 600, viewport: 300, rowHeight: 60, count: 1000, overscan: 2 });
    expect(mid.start).toBe(8);
    expect(mid.end).toBe(17);
    expect(mid.offset).toBe(8 * 60);
  });

  it("clamps at the end and handles empty lists", () => {
    const r = visibleRange({ scrollTop: 59_900, viewport: 300, rowHeight: 60, count: 1000, overscan: 2 });
    expect(r.end).toBe(1000);
    expect(visibleRange({ scrollTop: 0, viewport: 300, rowHeight: 60, count: 0, overscan: 2 })).toEqual({ start: 0, end: 0, offset: 0, total: 0 });
  });

  it("scrolls just enough to reveal the selected row", () => {
    expect(revealScrollTop({ index: 0, scrollTop: 0, viewport: 300, rowHeight: 60 })).toBe(0);
    expect(revealScrollTop({ index: 5, scrollTop: 0, viewport: 300, rowHeight: 60 })).toBe(60);
    expect(revealScrollTop({ index: 2, scrollTop: 300, viewport: 300, rowHeight: 60 })).toBe(120);
    expect(revealScrollTop({ index: 6, scrollTop: 120, viewport: 300, rowHeight: 60 })).toBe(120);
  });

  it("aligns the scroll offset to a row so scrolling within a row changes nothing", () => {
    expect(rowAlignedScrollTop(0, 56)).toBe(0);
    expect(rowAlignedScrollTop(55, 56)).toBe(0);
    expect(rowAlignedScrollTop(56, 56)).toBe(56);
    expect(rowAlignedScrollTop(170, 56)).toBe(168);
    expect(rowAlignedScrollTop(-20, 56)).toBe(0);
    expect(rowAlignedScrollTop(100, 0)).toBe(0);
  });

  it("still renders every row on screen from the aligned offset (viewport + one row)", () => {
    const rowHeight = 56;
    const viewport = 420;
    for (let scrollTop = 0; scrollTop <= 3000; scrollTop += 7) {
      const exact = visibleRange({ scrollTop, viewport, rowHeight, count: 200, overscan: 0 });
      const aligned = visibleRange({ scrollTop: rowAlignedScrollTop(scrollTop, rowHeight), viewport: viewport + rowHeight, rowHeight, count: 200, overscan: 0 });
      expect(aligned.start).toBe(exact.start);
      expect(aligned.end).toBeGreaterThanOrEqual(exact.end);
      expect(aligned.end - exact.end).toBeLessThanOrEqual(1);
    }
  });
});

describe("keyboard navigation", () => {
  it("moves and clamps the selection", () => {
    expect(moveSelection(0, 1, 5)).toBe(1);
    expect(moveSelection(4, 1, 5)).toBe(4);
    expect(moveSelection(0, -1, 5)).toBe(0);
    expect(moveSelection(2, 10, 5)).toBe(4);
    expect(moveSelection(3, 0, 0)).toBe(0);
  });

  it("cycles filters in both directions", () => {
    expect(FILTERS.map((f) => f.label)).toEqual(["Todos", "Textos", "Enlaces", "Imágenes", "Videos", "Archivos"]);
    expect(nextFilter("all", 1)).toBe("text");
    expect(nextFilter("file", 1)).toBe("all");
    expect(nextFilter("all", -1)).toBe("file");
  });
});

describe("display helpers", () => {
  it("validates colors for the swatch", () => {
    expect(cssColor(" #7A3CFF ")).toBe("#7A3CFF");
    expect(cssColor("rgb(1, 2, 3)")).toBe("rgb(1, 2, 3)");
    expect(cssColor("url(javascript:x)")).toBeNull();
    expect(cssColor("red; background: x")).toBeNull();
  });

  it("picks readable ink for a custom panel color", () => {
    expect(inkFor("#ffffff")).toBe("dark");
    expect(inkFor("#101010")).toBe("light");
    expect(inkFor("#f2e9ff")).toBe("dark");
    expect(inkFor("nope")).toBeNull();
  });

  it("uses dark ink on mid-tone panel colors, where it reads better than white", () => {
    expect(inkFor("#8a8a8a")).toBe("dark");
    expect(inkFor("#6a6a6a")).toBe("light");
  });

  it("keeps the ink of every panel color preset", () => {
    for (const c of ["#1d141f", "#0e1627", "#121e18", "#191a1d", "#2a1f12"]) expect(inkFor(c)).toBe("light");
    for (const c of ["#f7f2ea", "#f3f5f8"]) expect(inkFor(c)).toBe("dark");
  });

  it("labels kinds in Spanish", () => {
    expect(kindLabel(row({}))).toBe("Texto");
    expect(kindLabel(row({ textKind: "code" }))).toBe("Código");
    expect(kindLabel(row({ textKind: "color" }))).toBe("Color");
    expect(kindLabel(row({ kind: "link", textKind: null }))).toBe("Enlace");
    expect(kindLabel(row({ kind: "image", width: 1920, height: 1080 }))).toBe("Imagen · 1920×1080");
    expect(kindLabel(row({ kind: "file", paths: ["a", "b", "c"] }))).toBe("3 archivos");
    expect(kindLabel(row({ kind: "file", paths: ["a"] }))).toBe("Archivo");
    expect(kindLabel(row({ kind: "video" }))).toBe("Video");
  });

  it("builds compact previews", () => {
    expect(previewText(row({ text: "  uno\n\n  dos\tTres  " }))).toBe("uno dos Tres");
    expect(previewText(row({ textKind: "code", text: "fn a() {\n  1\n}" }))).toBe("fn a() {\n  1\n}");
    expect(previewText(row({ kind: "file", text: "a.pdf\nb.pdf" }))).toBe("a.pdf, b.pdf");
    expect(linkParts("https://www.example.com/a/b?c=1")).toEqual({ host: "example.com", rest: "/a/b?c=1" });
    expect(linkParts("www.ejemplo.com")).toEqual({ host: "ejemplo.com", rest: "" });
  });

  it("shows source app and time", () => {
    const now = 10 * 60_000;
    expect(metaLine(row({ sourceApp: "Chrome", lastUsedAt: now - 3 * 60_000 }), now)).toBe("Chrome · hace 3 min");
    expect(metaLine(row({ lastUsedAt: now }), now)).toBe("recién");
  });
});
