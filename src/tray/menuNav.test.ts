import { describe, expect, it } from "vitest";
import { keyToNav, moveFocus } from "./menuNav";

const all = (n: number) => Array.from({ length: n }, () => true);

describe("tray menu keyboard navigation", () => {
  it("first arrow press lands on the first or last item", () => {
    expect(moveFocus(-1, "next", all(5))).toBe(0);
    expect(moveFocus(-1, "prev", all(5))).toBe(4);
  });

  it("arrows cycle through the options", () => {
    expect(moveFocus(4, "next", all(5))).toBe(0);
    expect(moveFocus(0, "prev", all(5))).toBe(4);
    expect(moveFocus(2, "next", all(5))).toBe(3);
    expect(moveFocus(2, "prev", all(5))).toBe(1);
  });

  it("home and end jump to the edges", () => {
    expect(moveFocus(3, "first", all(5))).toBe(0);
    expect(moveFocus(1, "last", all(5))).toBe(4);
  });

  it("skips disabled items in both directions and at the edges", () => {
    const enabled = [false, true, false, true, false];
    expect(moveFocus(-1, "next", enabled)).toBe(1);
    expect(moveFocus(1, "next", enabled)).toBe(3);
    expect(moveFocus(3, "next", enabled)).toBe(1);
    expect(moveFocus(1, "prev", enabled)).toBe(3);
    expect(moveFocus(4, "first", enabled)).toBe(1);
    expect(moveFocus(0, "last", enabled)).toBe(3);
  });

  it("stays unfocused when nothing can take focus", () => {
    expect(moveFocus(-1, "next", [])).toBe(-1);
    expect(moveFocus(0, "next", [false, false])).toBe(-1);
  });

  it("maps keys to navigation intents", () => {
    expect(keyToNav("ArrowDown")).toBe("next");
    expect(keyToNav("ArrowRight")).toBe("next");
    expect(keyToNav("ArrowUp")).toBe("prev");
    expect(keyToNav("ArrowLeft")).toBe("prev");
    expect(keyToNav("Home")).toBe("first");
    expect(keyToNav("End")).toBe("last");
    expect(keyToNav("Tab")).toBe("next");
    expect(keyToNav("Tab", true)).toBe("prev");
    expect(keyToNav("Enter")).toBe("activate");
    expect(keyToNav(" ")).toBe("activate");
    expect(keyToNav("Escape")).toBe("close");
    expect(keyToNav("a")).toBeNull();
  });
});
