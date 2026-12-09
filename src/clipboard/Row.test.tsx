import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Row } from "./Row";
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

function render(item: ClipRow): HTMLElement {
  const host = document.createElement("div");
  host.innerHTML = renderToStaticMarkup(
    <Row item={item} index={0} selected={false} armed={false} fullText={undefined} now={0} onHover={() => {}} onAction={() => {}} />,
  );
  return host.firstElementChild as HTMLElement;
}

describe("Row preview", () => {
  it("drops the first code line's indentation but keeps the full text in the tooltip", () => {
    const text = "\n\t\tif (x) {\n\t\t\treturn 1;\n\t\t}";
    const el = render(row({ text, textKind: "code" }));
    expect(el.querySelector(".cb-row__text")!.textContent).toBe("if (x) {");
    expect(el.getAttribute("title")).toBe(text);
  });

  it("keeps the first non-blank code line", () => {
    const el = render(row({ text: "   \n    const a = 1;\n    const b = 2;", textKind: "code" }));
    expect(el.querySelector(".cb-row__text")!.textContent).toBe("const a = 1;");
  });

  it("leaves plain text previews as they were", () => {
    const el = render(row({ text: "  hola   mundo  " }));
    expect(el.querySelector(".cb-row__text")!.textContent).toBe("hola mundo");
  });
});
