import { act } from "react";
import { createRoot } from "react-dom/client";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { IconImage, IconVideo } from "./icons";
import { Row, type RowAction } from "./Row";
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

function render(item: ClipRow, extra: { quickKey?: number; quickSlot?: boolean; selected?: boolean } = {}): HTMLElement {
  const host = document.createElement("div");
  host.innerHTML = renderToStaticMarkup(
    <Row
      item={item}
      index={0}
      total={1}
      selected={extra.selected ?? false}
      armed={false}
      fullText={undefined}
      now={0}
      onHover={() => {}}
      onAction={() => {}}
      quickKey={extra.quickKey}
      quickSlot={extra.quickSlot}
    />,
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

describe("Row quick paste number", () => {
  it("shows no number and no shortcut without a quick key (feature off)", () => {
    const el = render(row({}));
    expect(el.querySelector(".cb-row__key")).toBeNull();
    expect(el.hasAttribute("aria-keyshortcuts")).toBe(false);
  });

  it("shows its number and announces Ctrl+N", () => {
    const el = render(row({}), { quickKey: 3 });
    expect(el.querySelector(".cb-row__key")!.textContent).toBe("3");
    expect(el.getAttribute("aria-keyshortcuts")).toBe("Control+3");
  });

  it("keeps an empty key slot past the ninth row so the right column stays put", () => {
    const el = render(row({}), { quickSlot: true });
    const slot = el.querySelector(".cb-row__key");
    expect(slot).not.toBeNull();
    expect(slot!.querySelector("kbd")).toBeNull();
    expect(el.hasAttribute("aria-keyshortcuts")).toBe(false);
  });

  it("keeps the number while the row is selected", () => {
    const el = render(row({}), { quickKey: 1, selected: true });
    expect(el.querySelector(".cb-row__key")!.textContent).toBe("1");
    expect(el.querySelector(".cb-row__actions")).not.toBeNull();
  });
});

describe("Row pin", () => {
  it("announces a pinned row that is not selected", () => {
    const pin = render(row({ pinned: true })).querySelector(".cb-row__pin")!;
    expect(pin.getAttribute("role")).toBe("img");
    expect(pin.getAttribute("aria-label")).toBe("Fijado");
  });
});

describe("Row thumbnail", () => {
  function mount(item: ClipRow) {
    (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    const host = document.createElement("div");
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() =>
      root.render(<Row item={item} index={0} total={1} selected={false} armed={false} fullText={undefined} now={0} onHover={() => {}} onAction={() => {}} />),
    );
    return {
      tile: () => host.querySelector<HTMLElement>(".cb-tile")!,
      done: () => {
        act(() => root.unmount());
        host.remove();
      },
    };
  }

  it("starts hidden while it loads and fades in once loaded", () => {
    const m = mount(row({ kind: "image", text: null, thumbUrl: "ct://localhost/thumb/1" }));
    const img = m.tile().querySelector("img")!;
    expect(img.hasAttribute("data-loading")).toBe(true);
    act(() => void img.dispatchEvent(new Event("load")));
    expect(img.hasAttribute("data-loading")).toBe(false);
    m.done();
  });

  it("falls back to the kind's icon when the thumbnail cannot be shown", () => {
    const m = mount(row({ kind: "image", text: null, thumbUrl: "ct://localhost/thumb/1" }));
    act(() => void m.tile().querySelector("img")!.dispatchEvent(new Event("error")));
    expect(m.tile().querySelector("img")).toBeNull();
    expect(m.tile().innerHTML).toBe(renderToStaticMarkup(<IconImage />));
    m.done();

    const v = mount(row({ kind: "video", text: null, thumbUrl: "ct://localhost/thumb/2" }));
    act(() => void v.tile().querySelector("img")!.dispatchEvent(new Event("error")));
    expect(v.tile().innerHTML).toBe(renderToStaticMarkup(<IconVideo />));
    v.done();
  });
});

describe("Row delete confirm", () => {
  const TRASH = 'button[aria-label="Eliminar (Supr)"]';

  function mount(item: ClipRow, onAction: (action: RowAction, item: ClipRow) => void) {
    (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    const host = document.createElement("div");
    document.body.appendChild(host);
    const root = createRoot(host);
    return {
      host,
      // The panel arms the row after the first "delete" and passes armed back in.
      show: (armed: boolean) =>
        act(() =>
          root.render(<Row item={item} index={0} total={1} selected armed={armed} fullText={undefined} now={0} onHover={() => {}} onAction={onAction} />),
        ),
      // `detail` is the click count: 1 for a single click, 2 for the second
      // click of a double-click, 0 for Enter or Space on the focused key.
      click: (selector: string, detail: number) =>
        act(() => void host.querySelector(selector)!.dispatchEvent(new MouseEvent("click", { bubbles: true, detail }))),
      done: () => {
        act(() => root.unmount());
        host.remove();
      },
    };
  }

  it("does not delete with the second click of a double-click on the trash key", () => {
    const item = row({});
    const onAction = vi.fn();
    const m = mount(item, onAction);
    m.show(false);
    m.click(TRASH, 1);
    expect(onAction).toHaveBeenCalledTimes(1);
    expect(onAction).toHaveBeenLastCalledWith("delete", item);
    // The confirm now sits where the trash key was, under the pointer.
    m.show(true);
    expect(m.host.querySelector(TRASH)).toBeNull();
    m.click(".cb-confirm", 2);
    expect(onAction).toHaveBeenCalledTimes(1);
    m.done();
  });

  it("confirms the delete on a fresh click or a key press", () => {
    const item = row({});
    const onAction = vi.fn();
    const m = mount(item, onAction);
    m.show(true);
    m.click(".cb-confirm", 1);
    expect(onAction).toHaveBeenCalledTimes(1);
    expect(onAction).toHaveBeenLastCalledWith("delete", item);
    m.click(".cb-confirm", 0);
    expect(onAction).toHaveBeenCalledTimes(2);
    expect(onAction).toHaveBeenLastCalledWith("delete", item);
    m.done();
  });
});
