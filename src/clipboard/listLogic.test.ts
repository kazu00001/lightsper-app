import { describe, expect, it } from "vitest";
import { boundedPut, createHoverGate, mergeFirstPage, quickPasteSlot, QUICK_PASTE_ROWS, rowShortcut, selectionAfterRefresh } from "./listLogic";

const ids = (...s: string[]) => s.map((id) => ({ id }));

describe("selection follows the item", () => {
  it("keeps the same item when a pin moves it", () => {
    expect(selectionAfterRefresh("c", 2, ids("c", "a", "b"))).toBe(0);
  });
  it("falls back to the clamped index when the item is gone", () => {
    expect(selectionAfterRefresh("x", 5, ids("a", "b"))).toBe(1);
    expect(selectionAfterRefresh(null, 1, ids("a", "b", "c"))).toBe(1);
    expect(selectionAfterRefresh("a", 3, [])).toBe(0);
  });
});

describe("merging the refreshed first page", () => {
  it("keeps rows loaded below the page", () => {
    const loaded = ids("a", "b", "c", "d", "e", "f");
    expect(mergeFirstPage(loaded, ids("a", "b", "c"), 6, 3).map((r) => r.id)).toEqual(["a", "b", "c", "d", "e", "f"]);
  });
  it("handles a new item on top, a delete and a pin", () => {
    const loaded = ids("a", "b", "c", "d", "e");
    expect(mergeFirstPage(loaded, ids("n", "a", "b"), 6, 3).map((r) => r.id)).toEqual(["n", "a", "b", "c", "d", "e"]);
    expect(mergeFirstPage(loaded, ids("a", "c", "d"), 4, 3).map((r) => r.id)).toEqual(["a", "c", "d", "e"]);
    // pinning "e" moves it to the top; nothing is lost or duplicated
    expect(mergeFirstPage(loaded, ids("e", "a", "b"), 5, 3).map((r) => r.id)).toEqual(["e", "a", "b", "c", "d"]);
  });
  it("returns the page when nothing was loaded beyond it", () => {
    expect(mergeFirstPage(ids("a"), ids("a", "b"), 2, 120)).toEqual(ids("a", "b"));
    expect(mergeFirstPage(ids("a", "b", "c"), ids("x", "y"), 9, 2)).toEqual(ids("x", "y"));
  });
  it("drops what the refresh no longer has inside the window it asked for", () => {
    // Cleared but for one pinned row, and the oldest loaded row deleted.
    expect(mergeFirstPage(ids("pin", "u1", "u2"), ids("pin"), 1, 120)).toEqual(ids("pin"));
    expect(mergeFirstPage(ids("a", "b", "c"), ids("a", "b"), 2, 120)).toEqual(ids("a", "b"));
  });
  it("trims an expired tail beyond the window", () => {
    expect(mergeFirstPage(ids("a", "b", "c", "d", "e"), ids("a", "b"), 3, 2)).toEqual(ids("a", "b", "c"));
  });
});

describe("bounded cache", () => {
  it("keeps the newest entries", () => {
    let c: Record<string, string> = {};
    for (const k of ["a", "b", "c", "d"]) c = boundedPut(c, k, k.toUpperCase(), 3);
    expect(Object.keys(c)).toEqual(["b", "c", "d"]);
    c = boundedPut(c, "b", "B2", 3);
    expect(Object.keys(c)).toEqual(["c", "d", "b"]);
  });
});

describe("hover gate", () => {
  it("ignores the stationary pointer and opens after real movement", () => {
    const g = createHoverGate(4);
    expect(g.accept(100, 100)).toBe(false);
    expect(g.accept(101, 100)).toBe(false);
    expect(g.accept(110, 100)).toBe(true);
    expect(g.accept(110, 100)).toBe(true);
    g.reset();
    expect(g.accept(110, 100)).toBe(false);
  });
});

describe("row shortcuts", () => {
  const k = (key: string, shiftKey = false) => ({ key, ctrlKey: true, shiftKey });
  it("maps keyboard-only actions by kind", () => {
    expect(rowShortcut(k("e"), { kind: "image" })).toBe("edit");
    expect(rowShortcut(k("e"), { kind: "text" })).toBeNull();
    expect(rowShortcut(k("t"), { kind: "video" })).toBe("trim");
    expect(rowShortcut(k("o"), { kind: "link" })).toBe("open");
    expect(rowShortcut(k("O", true), { kind: "file" })).toBe("reveal");
    expect(rowShortcut(k("O", true), { kind: "link" })).toBeNull();
    expect(rowShortcut({ key: "e", ctrlKey: false, shiftKey: false }, { kind: "image" })).toBeNull();
    expect(rowShortcut(k("e"), undefined)).toBeNull();
  });
});

describe("quick paste with numbers", () => {
  const k = (code: string, mods: { key?: string; ctrlKey?: boolean; altKey?: boolean; shiftKey?: boolean; metaKey?: boolean; repeat?: boolean } = {}) => ({
    code,
    ctrlKey: true,
    altKey: false,
    shiftKey: false,
    metaKey: false,
    repeat: false,
    ...mods,
  });

  it("is off unless the setting is on (the panel keeps its previous keys)", () => {
    for (let n = 1; n <= 9; n++) expect(quickPasteSlot(k(`Digit${n}`), false)).toBeNull();
  });

  it("maps Ctrl+1..Ctrl+9 to rows 1..9 (index 0..8), top row and numpad", () => {
    expect(QUICK_PASTE_ROWS).toBe(9);
    for (let n = 1; n <= 9; n++) {
      expect(quickPasteSlot(k(`Digit${n}`), true)).toBe(n - 1);
      expect(quickPasteSlot(k(`Numpad${n}`), true)).toBe(n - 1);
    }
  });

  it("ignores other keys and modifiers: AltGr symbols, Shift, no Ctrl, 0 and repeats", () => {
    // AltGr (Ctrl+Alt) types "@" or "#" on Spanish keyboards: never paste.
    expect(quickPasteSlot(k("Digit2", { altKey: true }), true)).toBeNull();
    expect(quickPasteSlot(k("Digit1", { shiftKey: true }), true)).toBeNull();
    expect(quickPasteSlot(k("Digit1", { ctrlKey: false }), true)).toBeNull();
    expect(quickPasteSlot(k("Digit0"), true)).toBeNull();
    expect(quickPasteSlot(k("Numpad0"), true)).toBeNull();
    expect(quickPasteSlot(k("KeyC"), true)).toBeNull();
    expect(quickPasteSlot(k("Digit1", { repeat: true }), true)).toBeNull();
  });

  it("leaves numpad navigation alone when NumLock is off (ArrowDown, PageDown...)", () => {
    expect(quickPasteSlot(k("Numpad2", { key: "ArrowDown" }), true)).toBeNull();
    expect(quickPasteSlot(k("Numpad3", { key: "PageDown" }), true)).toBeNull();
    expect(quickPasteSlot(k("Numpad7", { key: "Home" }), true)).toBeNull();
    // NumLock on: the numpad types the digit and pastes.
    expect(quickPasteSlot(k("Numpad2", { key: "2" }), true)).toBe(1);
    // Top-row keys match by position whatever they type (AZERTY "é" on Digit2).
    expect(quickPasteSlot(k("Digit2", { key: "é" }), true)).toBe(1);
  });
});
