// @vitest-environment jsdom
// Esc and Ctrl+W close Settings, but never while something else owns the key.

import { describe, expect, it } from "vitest";
import { readKeyState, settingsKeyAction, type KeyState } from "./keys";

const idle: KeyState = { capturing: false, overlay: false, editing: false, searchText: "" };
const key = (k: string, extra: Partial<KeyboardEvent> = {}) => ({ key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...extra });

describe("settingsKeyAction", () => {
  it("closes on Esc when nothing is capturing, open or typed", () => {
    expect(settingsKeyAction(key("Escape"), idle)).toBe("close");
  });

  it("leaves Esc alone while a hotkey field captures keys", () => {
    expect(settingsKeyAction(key("Escape"), { ...idle, capturing: true })).toBeNull();
  });

  it("leaves Esc to an open dialog or menu", () => {
    expect(settingsKeyAction(key("Escape"), { ...idle, overlay: true })).toBeNull();
  });

  it("leaves Esc to a text editor", () => {
    expect(settingsKeyAction(key("Escape"), { ...idle, editing: true })).toBeNull();
  });

  it("lets Esc clear the search first; an empty search closes", () => {
    expect(settingsKeyAction(key("Escape"), { ...idle, searchText: "atajos" })).toBeNull();
    expect(settingsKeyAction(key("Escape"), { ...idle, searchText: "   " })).toBe("close");
  });

  it("respects a key someone already handled", () => {
    expect(settingsKeyAction(key("Escape", { defaultPrevented: true }), idle)).toBeNull();
  });

  it("ignores Esc with modifiers", () => {
    expect(settingsKeyAction(key("Escape", { shiftKey: true }), idle)).toBeNull();
    expect(settingsKeyAction(key("Escape", { ctrlKey: true }), idle)).toBeNull();
  });

  it("closes on Ctrl+W (any case) even inside a text field or with search text", () => {
    expect(settingsKeyAction(key("w", { ctrlKey: true }), idle)).toBe("close");
    expect(settingsKeyAction(key("W", { ctrlKey: true }), { ...idle, editing: true, searchText: "x" })).toBe("close");
  });

  it("does not close on Ctrl+W while a hotkey field captures keys, nor on a bare W", () => {
    expect(settingsKeyAction(key("w", { ctrlKey: true }), { ...idle, capturing: true })).toBeNull();
    expect(settingsKeyAction(key("w"), idle)).toBeNull();
    expect(settingsKeyAction(key("w", { ctrlKey: true, shiftKey: true }), idle)).toBeNull();
  });
});

describe("readKeyState", () => {
  const dom = (html: string) => {
    document.body.innerHTML = html;
    return document;
  };

  it("sees a capturing hotkey field, a dialog and an editable target", () => {
    expect(readKeyState(dom('<div class="hotkey__field is-editing"></div>'), document.body, null).capturing).toBe(true);
    expect(readKeyState(dom('<section role="dialog"></section>'), document.body, null).overlay).toBe(true);
    expect(readKeyState(dom("<div></div>"), document.body, null)).toEqual(idle);
    expect(readKeyState(dom("<textarea></textarea>"), document.querySelector("textarea"), null).editing).toBe(true);
    expect(readKeyState(dom("<select></select>"), document.querySelector("select"), null).editing).toBe(true);
  });

  it("does not count the search box as an editor and reads its text", () => {
    dom('<input type="search" value="hola">');
    const search = document.querySelector("input")!;
    const st = readKeyState(document, search, search);
    expect(st.editing).toBe(false);
    expect(st.searchText).toBe("hola");
  });

  it("counts any other text input as an editor", () => {
    dom('<input type="text"><input type="search">');
    const [text, search] = Array.from(document.querySelectorAll("input"));
    expect(readKeyState(document, text, search).editing).toBe(true);
  });

  it("closes on Esc when the search holds text but the key landed elsewhere", () => {
    dom('<input type="search" value="atajo"><nav><button data-section="hotkeys">Atajos</button></nav>');
    const search = document.querySelector("input")!;
    const button = document.querySelector("button")!;
    expect(settingsKeyAction(key("Escape"), readKeyState(document, button, search))).toBe("close");
  });

  it("in the search box, Esc leaves the text to the box and closes once it is empty", () => {
    dom('<input type="search" value="atajo">');
    const search = document.querySelector("input")!;
    expect(settingsKeyAction(key("Escape"), readKeyState(document, search, search))).toBeNull();
    search.value = "";
    expect(settingsKeyAction(key("Escape"), readKeyState(document, search, search))).toBe("close");
  });

  it.each([
    { editor: "a transcript editor", html: '<div class="transcript-editor"><div class="transcript-editor__actions"><button>Copiar</button></div></div>' },
    { editor: "a dictionary rule editor", html: '<form class="list-row dict-row is-editing"><button>Cancelar</button></form>' },
  ])("leaves Esc to $editor when the key lands on one of its buttons, and Ctrl+W still closes", ({ html }) => {
    dom(html);
    const st = readKeyState(document, document.querySelector("button"), null);
    expect(st.editing).toBe(true);
    expect(settingsKeyAction(key("Escape"), st)).toBeNull();
    expect(settingsKeyAction(key("w", { ctrlKey: true }), st)).toBe("close");
  });

  it("still closes on Esc from a button outside any open editor", () => {
    dom('<div class="list-row dict-row"><button>Editar regla</button></div><div class="transcript-editor"></div><button>Atajos</button>');
    for (const button of document.querySelectorAll("button")) {
      expect(settingsKeyAction(key("Escape"), readKeyState(document, button, null))).toBe("close");
    }
  });
});
